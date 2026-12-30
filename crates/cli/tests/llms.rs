//! The installed guide and the CLI behavior it documents.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path};
use std::process::{Command, Output};

use serde_json::Value;

fn repository_root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn read_guide() -> String {
    fs::read_to_string(repository_root().join("llms.txt"))
        .expect("read the guide")
        .replace("\r\n", "\n")
}

fn isolated_command(directory: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_gosanja"));
    command.env_clear().current_dir(directory);
    command
}

fn run_cli(directory: &Path, args: &[&str]) -> Output {
    isolated_command(directory)
        .args(args)
        .output()
        .expect("run gosanja")
}

fn assert_exit(output: &Output, expected: i32, label: &str) {
    assert_eq!(
        output.status.code(),
        Some(expected),
        "{label}\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn json(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).expect("JSON output")
}

fn section<'a>(guide: &'a str, heading: &str) -> &'a str {
    let marker = format!("\n{heading}\n");
    let (_, rest) = guide
        .split_once(&marker)
        .unwrap_or_else(|| panic!("missing guide heading {heading}"));
    assert!(
        !rest.contains(&marker) && !rest.starts_with(&marker[1..]),
        "duplicate guide heading {heading}"
    );
    rest.split("\n#").next().expect("section").trim()
}

fn fence<'a>(guide: &'a str, heading: &str, language: &str) -> &'a str {
    let body = section(guide, heading)
        .strip_prefix(&format!("```{language}\n"))
        .and_then(|body| body.strip_suffix("\n```"))
        .unwrap_or_else(|| panic!("expected a complete {language} fence under {heading}"));
    assert!(
        !body.trim().is_empty() && !body.contains("```"),
        "expected one nonempty fence under {heading}"
    );
    body
}

#[test]
fn installed_binary_prints_the_guide_from_an_empty_directory() {
    let scratch = tempfile::tempdir().expect("scratch directory");
    let output = run_cli(scratch.path(), &["llms"]);
    assert_exit(&output, 0, "gosanja llms");
    assert_eq!(output.stderr, b"");
    let guide = fs::read(repository_root().join("llms.txt")).expect("read the guide");
    assert_eq!(output.stdout, guide);
    assert!(guide.ends_with(b"\n"));
}

#[test]
fn extra_arguments_are_usage_errors() {
    let scratch = tempfile::tempdir().expect("scratch directory");
    let output = run_cli(scratch.path(), &["llms", "extra"]);
    assert_exit(&output, 2, "gosanja llms extra");
    assert_eq!(output.stdout, b"");
    let diagnostic = String::from_utf8_lossy(&output.stderr);
    assert!(diagnostic.contains("llms takes no arguments"));
    assert!(diagnostic.lines().any(|line| line.trim() == "gosanja llms"));
}

#[cfg(target_os = "linux")]
#[test]
fn an_unwritable_stdout_exits_three() {
    let scratch = tempfile::tempdir().expect("scratch directory");
    let full = fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .expect("open /dev/full");
    let output = isolated_command(scratch.path())
        .arg("llms")
        .stdout(full)
        .output()
        .expect("run gosanja");
    assert_exit(&output, 3, "gosanja llms with unwritable stdout");
    assert!(output.stderr.starts_with(b"gosanja: "));
}

#[test]
fn documentation_links_resolve_in_the_source_tree() {
    let guide = read_guide();
    assert!(guide.starts_with("# gosanja"));
    let targets: Vec<_> = guide
        .lines()
        .filter_map(|line| line.strip_prefix("- ["))
        .map(|link| {
            let (_, target) = link.split_once("](").expect("Markdown link");
            let (target, _) = target.split_once(')').expect("closing link parenthesis");
            let path = Path::new(target);
            assert!(
                path.components()
                    .all(|part| matches!(part, Component::Normal(_)))
            );
            assert!(
                repository_root().join(path).is_file(),
                "broken doc link {target}"
            );
            target
        })
        .collect();
    assert!(targets.contains(&"spec/structure.md"));
    assert!(targets.contains(&"docs/structure-policy.md"));
}

fn worked_example(directory: &Path, guide: &str) -> [Output; 3] {
    let fixture = repository_root().join("fixtures/rust-basic");
    fs::create_dir_all(directory.join("project/src")).expect("fixture directory");
    for path in ["Cargo.toml", "index.scip", "src/lib.rs", "src/views.rs"] {
        fs::copy(fixture.join(path), directory.join("project").join(path)).expect("copy fixture");
    }
    let policy = fence(guide, "### Example policy", "toml");
    fs::write(directory.join("policy.toml"), policy).expect("write the guide's policy");

    let mut structure_examples = Vec::new();
    for line in fence(guide, "### Worked example", "sh").lines() {
        let (command, annotation) = line
            .rsplit_once(" # exit ")
            .expect("example exit annotation");
        let args: Vec<_> = command
            .strip_prefix("gosanja ")
            .expect("example starts with gosanja")
            .split_ascii_whitespace()
            .collect();
        assert!(
            !args.is_empty()
                && args.iter().all(|arg| arg
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-_./".contains(&byte))),
            "expected simple example arguments in {line}"
        );
        let output = run_cli(directory, &args);
        assert_exit(
            &output,
            annotation.parse().expect("numeric example exit"),
            line,
        );
        if args.first() == Some(&"structure") {
            structure_examples.push(output);
        }
    }
    structure_examples
        .try_into()
        .expect("expected check and both explain examples")
}

#[test]
fn worked_example_produces_the_documented_outputs() {
    let guide = read_guide();
    let scratch = tempfile::tempdir().expect("scratch directory");
    let directory = scratch.path();
    let [passing, explanation, declaration] = worked_example(directory, &guide);
    for bundle in ["baseline", "candidate", "delta"] {
        assert!(
            directory.join(bundle).join("manifest.json").is_file(),
            "{bundle}"
        );
    }
    let manifest = json(&fs::read(directory.join("candidate/manifest.json")).expect("manifest"));
    let passing_report = json(&passing.stdout);
    assert_eq!(
        passing_report["inputs"]["current"]["tool"],
        manifest["tool"]
    );
    assert_eq!(
        passing_report["inputs"]["current"]["scopes"],
        manifest["scopes"]
    );
    assert_eq!(json(&explanation.stdout)["module"], "src/lib.rs");
    let declaration_report = json(&declaration.stdout);
    assert_eq!(declaration_report["mode"], "config-only");
    assert_eq!(declaration_report["subject"], "src/lib.rs");
}

fn guide_exits(guide: &str) -> BTreeMap<(&str, &str), i32> {
    let mut table = section(guide, "### Structure exit status").lines();
    assert_eq!(table.next(), Some("| Form | Outcome | Exit |"));
    assert_eq!(table.next(), Some("| --- | --- | --- |"));
    let mut exits = BTreeMap::new();
    for line in table {
        let row = line
            .strip_prefix('|')
            .and_then(|row| row.strip_suffix('|'))
            .expect("exit row");
        let fields: Vec<_> = row.split('|').map(str::trim).collect();
        let [form, outcome, exit] = fields.as_slice() else {
            panic!("expected three cells in {line}");
        };
        assert!(
            exits
                .insert((*form, *outcome), exit.parse().expect("numeric exit"))
                .is_none(),
            "duplicate exit row {line}"
        );
    }
    exits
}

#[test]
fn structure_exit_rows_match_the_cli() {
    let guide = read_guide();
    let scratch = tempfile::tempdir().expect("scratch directory");
    let directory = scratch.path();
    let [passing, explanation, declaration] = worked_example(directory, &guide);

    let mut exits = guide_exits(&guide);
    let mut documented_exit = |form, outcome| {
        exits
            .remove(&(form, outcome))
            .unwrap_or_else(|| panic!("missing exit row {form}: {outcome}"))
    };
    let check = ["structure", "check", "candidate"];
    let explain = ["structure", "explain", "candidate", "src/lib.rs"];
    let config_only = ["structure", "explain", "--config-only", "src/lib.rs"];
    let policy = fence(&guide, "### Example policy", "toml");
    let violating_policy = policy.replace("group-by = \"module\"", "group-by = \"file\"");
    assert_ne!(violating_policy, policy);
    fs::write(directory.join("violation.toml"), violating_policy).expect("write violation policy");
    fs::write(
        directory.join("held.toml"),
        r#"
format-version = 1
[scope]
include = ["."]
[[rule]]
name = "cycles"
kind = "no-cycle-regression"
group-by = "file"
non-increasing = ["nodes-in-cycles"]
"#,
    )
    .expect("write cycle policy");

    let status = "no-observed-violations";
    assert_exit(&passing, documented_exit("check", status), status);
    assert_eq!(json(&passing.stdout)["status"], status);
    for (config, status) in [
        ("violation.toml", "violation"),
        ("held.toml", "indeterminate"),
    ] {
        let output = run_cli(
            directory,
            &[&check[..], &["--config", config, "--format", "json"]].concat(),
        );
        assert_exit(&output, documented_exit("check", status), status);
        assert_eq!(json(&output.stdout)["status"], status);
    }

    let explain_exit = documented_exit("snapshot explain", "report written");
    assert_exit(&explanation, explain_exit, "snapshot explain");
    let explain_violation = run_cli(
        directory,
        &[
            &explain[..],
            &["--config", "violation.toml", "--format", "json"],
        ]
        .concat(),
    );
    assert_exit(&explain_violation, explain_exit, "explain a violation");
    assert_eq!(json(&explain_violation.stdout)["status"], "violation");
    assert_exit(
        &declaration,
        documented_exit("declaration-only explain", "report written"),
        "declaration-only explain",
    );

    let refused = documented_exit("all forms", "usage refusal");
    let input_failed = documented_exit("all forms", "input failure");
    let review = ["structure", "review", "candidate"];
    for (config, status) in [
        ("policy.toml", "no-observed-violations"),
        ("violation.toml", "violation"),
        ("held.toml", "indeterminate"),
    ] {
        let output = run_cli(directory, &[&review[..], &["--config", config]].concat());
        assert_exit(&output, documented_exit("review", status), status);
    }
    for args in [&check[..], &explain[..], &config_only[..], &review[..]] {
        let format = if args == review {
            &[][..]
        } else {
            &["--format", "json"][..]
        };
        for (option, code) in [
            (&["--unknown-option"][..], refused),
            (&["--config", "missing.toml"][..], input_failed),
        ] {
            let output = run_cli(directory, &[args, format, option].concat());
            assert_exit(&output, code, &option.join(" "));
            assert_eq!(output.stdout, b"");
        }
    }
    assert!(exits.is_empty(), "unexpected guide exit rows: {exits:?}");
}
