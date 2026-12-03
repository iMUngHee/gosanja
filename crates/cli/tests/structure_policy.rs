use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

const DIRECTIONS: &str = r#"
format-version = 1
[scope]
include = ["."]
[[module]]
name = "alpha"
paths = ["alpha/"]
description = "Owns the entry point."
[[module]]
name = "beta"
paths = ["beta/"]
[[module]]
name = "gamma"
paths = ["gamma/"]
[[rule]]
name = "directions"
kind = "allowed-dependencies"
group-by = "module"
reference-site = "all"
test-site-pattern = '(^|/)tests/'
allowed = [{ from = "alpha", to = "beta" }, { from = "beta", to = "alpha", scope = "test" }]
"#;

const CYCLES: &str = r#"
format-version = 1
[scope]
include = ["."]
[[rule]]
name = "cycles"
kind = "no-cycle-regression"
group-by = "file"
reference-site = "all"
target-placement = "direct-definition"
non-increasing = ["nodes-in-cycles", "edges-in-cycles"]
"#;

const FILES: &[(&str, &str)] = &[
    ("alpha", "alpha/lib.rs"),
    ("beta", "beta/lib.rs"),
    ("delta", "delta/lib.rs"),
    ("gamma", "gamma/lib.rs"),
];

fn gosanja(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_gosanja"))
        .env_clear()
        .current_dir(root)
        .args(args)
        .output()
        .expect("run gosanja")
}

fn path_text(path: &Path) -> &str {
    path.to_str().expect("test paths are UTF-8")
}

fn key(name: &str) -> String {
    format!("cargo:{name}:{name}().")
}

fn reference(from: &str, to: &str, file: &str, lines: &[u32]) -> Value {
    let sites: Vec<_> = lines
        .iter()
        .map(|line| json!([file, line, 0, line, 1]))
        .collect();
    json!({"from": key(from), "to": key(to), "rel": "ref", "roles": [], "sites": sites,
           "src": "core:reference-in-body"})
}

fn snapshot(
    root: &Path,
    name: &str,
    files: &[(&str, &str)],
    mut relations: Vec<Value>,
    gaps: &[Value],
) -> PathBuf {
    let dir = root.join(name);
    fs::create_dir(&dir).expect("snapshot directory");
    let mut file_rows: Vec<_> = files
        .iter()
        .map(|(_, file)| json!({"path":file,"language":"rust","bytes":50,"lines":10,"sha256":"0".repeat(64)}))
        .collect();
    file_rows.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    let mut entities: Vec<_> = files
        .iter()
        .map(|(name, file)| {
            json!({
                "key":key(name),"symbol":format!("fixture cargo {name} 1.0.0 {name}()."),
                "kind":"rust:function","role":"callable","name":name,
                "def":{"file":file,"name":[0,0,0,1],"body":[0,0,9,0],"body_src":"scip:fixture"},
                "src":"scip:fixture"
            })
        })
        .collect();
    entities.sort_by(|a, b| a["key"].as_str().cmp(&b["key"].as_str()));
    relations.sort_by(|a, b| {
        (a["from"].as_str(), a["to"].as_str()).cmp(&(b["from"].as_str(), b["to"].as_str()))
    });
    let manifest = json!({
        "format":"gosanja-snapshot","schema":"0.9","tool":{"name":"gosanja","version":"0.4.0"},
        "project":{"name":"fixture"},"scopes":[{"path":".","indexers":[{"name":"fixture","version":"1.0.0"}],
        "layers":{"base":"present","syntax":"absent","calls":"absent","build":"absent"},"builds":[]}],
        "counts":{"files":files.len(),"entities":entities.len(),"externals":0,"relations":relations.len(),
        "syntax":0,"gaps":gaps.len(),"targets":0,"dropped_local_references":0}
    });
    fs::write(dir.join("manifest.json"), format!("{manifest}\n")).expect("manifest");
    for (table, rows) in [
        ("files", file_rows.as_slice()),
        ("entities", entities.as_slice()),
        ("relations", relations.as_slice()),
        ("gaps", gaps),
        ("externals", &[]),
        ("syntax", &[]),
        ("targets", &[]),
    ] {
        let mut text = String::new();
        for row in rows {
            use std::fmt::Write as _;
            writeln!(text, "{row}").expect("row");
        }
        fs::write(dir.join(format!("{table}.jsonl")), text).expect("table");
    }
    assert_status(&gosanja(root, &["validate", path_text(&dir)]), 0);
    dir
}

fn assert_status(output: &Output, expected: i32) {
    assert_eq!(
        output.status.code(),
        Some(expected),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn check(root: &Path, current: &Path, previous: Option<&Path>, code: i32) -> Value {
    let mut args = vec!["structure", "check", path_text(current), "--format", "json"];
    if let Some(previous) = previous {
        args.extend(["--previous", path_text(previous)]);
    }
    let output = gosanja(root, &args);
    assert_status(&output, code);
    serde_json::from_slice(&output.stdout).expect("JSON result")
}

#[test]
fn coverage_states() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    let files = &[FILES[0], FILES[1], FILES[3]];
    let permitted = reference("alpha", "beta", "alpha/lib.rs", &[1]);
    let gap = json!({"gap":"source-unavailable","file":"beta/missing.rs","src":"scip:fixture"});
    let note = json!({"gap":"unattributed-references","file":"gamma/lib.rs","count":40,"src":"core:reference-in-body"});
    let complete = snapshot(
        root,
        "complete",
        files,
        vec![permitted.clone()],
        std::slice::from_ref(&note),
    );
    let observed = check(root, &complete, None, 0);
    assert_eq!(observed["status"], "no-observed-violations");
    let reported_note = &observed["rules"][0]["coverage"]["notes"][0];
    assert_eq!(reported_note["gap"], "unattributed-references");
    assert_eq!(reported_note["groups"], json!(["gamma"]));
    assert_eq!(reported_note["occurrences"], 40);
    let partial = snapshot(
        root,
        "partial",
        files,
        vec![permitted.clone()],
        &[gap.clone(), note.clone()],
    );
    let report = check(root, &partial, None, 4);
    assert_eq!(report["status"], "indeterminate");
    assert_eq!(
        report["rules"][0]["coverage"]["held-pairs"]
            .as_array()
            .expect("held pairs")
            .len(),
        3
    );
    let violation = snapshot(
        root,
        "violation",
        files,
        vec![permitted, reference("gamma", "alpha", "gamma/lib.rs", &[1])],
        &[gap, note],
    );
    let report = check(root, &violation, None, 1);
    assert_eq!(report["status"], "violation");
    assert_eq!(
        report["rules"][0]["coverage"]["held-pairs"]
            .as_array()
            .expect("held pairs")
            .len(),
        3
    );
}

#[test]
fn cycle_comparison() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), CYCLES).expect("policy");
    let before = snapshot(
        root,
        "before",
        FILES,
        vec![
            reference("alpha", "beta", "alpha/lib.rs", &[1]),
            reference("beta", "alpha", "beta/lib.rs", &[1]),
        ],
        &[],
    );
    let after = snapshot(
        root,
        "after",
        FILES,
        vec![
            reference("gamma", "delta", "gamma/lib.rs", &[1]),
            reference("delta", "gamma", "delta/lib.rs", &[1]),
        ],
        &[],
    );
    let report = check(root, &after, Some(&before), 0);
    let comparison = &report["rules"][0]["comparison"];
    assert_eq!(
        comparison["added-components"],
        json!([["delta/lib.rs", "gamma/lib.rs"]])
    );
    assert_eq!(
        comparison["removed-components"],
        json!([["alpha/lib.rs", "beta/lib.rs"]])
    );
    assert_eq!(check(root, &after, None, 4)["status"], "indeterminate");
    let manifest = before.join("manifest.json");
    let mut input: Value =
        serde_json::from_slice(&fs::read(&manifest).expect("manifest")).expect("JSON");
    input["scopes"][0]["indexers"][0]["version"] = json!("2.0.0");
    fs::write(&manifest, format!("{input}\n")).expect("different indexer pin");
    assert_eq!(
        check(root, &after, Some(&before), 4)["status"],
        "indeterminate"
    );
}

#[test]
fn nodes_in_cycles_take_precedence_over_internal_edges() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), CYCLES).expect("policy");
    let ring = ["alpha", "beta", "gamma", "delta"];
    let before = snapshot(
        root,
        "before",
        FILES,
        ring.iter()
            .zip(ring.iter().cycle().skip(1))
            .map(|(&from, &to)| {
                reference(
                    from,
                    to,
                    FILES.iter().find(|file| file.0 == from).expect("file").1,
                    &[1],
                )
            })
            .collect(),
        &[],
    );
    let dense = &FILES[..3];
    let after = snapshot(
        root,
        "after",
        FILES,
        dense
            .iter()
            .flat_map(|&(from, path)| {
                dense
                    .iter()
                    .filter(move |&&(to, _)| to != from)
                    .map(move |&(to, _)| reference(from, to, path, &[1]))
            })
            .collect(),
        &[],
    );
    let report = check(root, &after, Some(&before), 0);
    let comparison = &report["rules"][0]["comparison"];
    assert_eq!(
        comparison["previous"],
        json!({"nodes-in-cycles":4,"edges-in-cycles":4})
    );
    assert_eq!(
        comparison["current"],
        json!({"nodes-in-cycles":3,"edges-in-cycles":6})
    );
    let report = check(root, &before, Some(&after), 1);
    let cycle = report["rules"][0]["violations"][0]["cycle"]
        .as_array()
        .expect("cycle evidence");
    assert_eq!(cycle.len(), 4);
    for (edge, next) in cycle.iter().zip(cycle.iter().cycle().skip(1)) {
        assert_eq!(edge["to"], next["from"]);
        assert_eq!(edge["sites"][0]["line"], 2);
    }
}

#[test]
fn refuses_bad_policy_before_graph_projection() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    for (from, to, diagnostic) in [
        ("format-version = 1", "format-version = 2", "format-version"),
        ("group-by", "group-type", "group-type"),
        ("name = \"beta\"", "name = \"alpha\"", "duplicate module"),
        ("to = \"beta\"", "to = \"unknown\"", "unknown endpoint"),
        ("'(^|/)tests/'", "'['", "test-site-pattern"),
        (
            "paths = [\"alpha/\"]",
            "paths = [\"../alpha/\"]",
            "invalid repository-relative path",
        ),
    ] {
        fs::write(root.join("gosanja.toml"), DIRECTIONS.replace(from, to)).expect("policy");
        let output = gosanja(root, &["structure", "check", "unread-snapshot"]);
        assert_status(&output, 2);
        assert_eq!(output.stdout, b"");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(diagnostic),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn missing_syntax_does_not_turn_a_test_only_permission_into_a_violation() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let declaration = DIRECTIONS.replace(
        "test-site-pattern",
        "test-attribute-pattern = 'test-marker'\ntest-site-pattern",
    );
    fs::write(root.join("gosanja.toml"), declaration).expect("policy");
    let snapshot = snapshot(
        root,
        "current",
        &[FILES[0], FILES[1], FILES[3]],
        vec![reference("beta", "alpha", "beta/lib.rs", &[2])],
        &[],
    );
    let report = check(root, &snapshot, None, 4);
    assert_eq!(report["rules"][0]["violations"], json!([]));
    assert!(
        report["rules"][0]["coverage"]["held-pairs"]
            .as_array()
            .expect("held pairs")
            .iter()
            .any(|pair| pair == &json!({"from": "beta", "to": "alpha", "scope": "production"}))
    );
}

#[test]
fn evidence_and_guidance() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    let snapshot = snapshot(
        root,
        "current",
        &[FILES[0], FILES[1], FILES[3]],
        vec![reference("gamma", "alpha", "gamma/lib.rs", &[1, 2, 3, 4])],
        &[],
    );
    let report = check(root, &snapshot, None, 1);
    let violation = &report["rules"][0]["violations"][0];
    assert_eq!(violation["remaining-sites"], 1);
    assert_eq!(
        violation["sites"][0],
        json!({"file":"gamma/lib.rs","line":2})
    );
    assert_eq!(violation["sites"].as_array().expect("sites").len(), 3);
    let text = gosanja(root, &["structure", "check", path_text(&snapshot)]);
    assert_status(&text, 1);
    assert!(String::from_utf8_lossy(&text.stdout).contains("observed violation"));
    let args = ["structure", "explain", path_text(&snapshot), "alpha"];
    let guide = gosanja(root, &args);
    assert_status(&guide, 0);
    assert_eq!(guide.stdout, gosanja(root, &args).stdout);
    let guide = String::from_utf8(guide.stdout).expect("guide is UTF-8");
    for expected in [
        "Owns the entry point.",
        "alpha -> beta",
        "gamma -> alpha",
        "gamma/lib.rs:2",
    ] {
        assert!(guide.contains(expected), "{expected} is missing in {guide}");
    }
}

#[test]
fn incomplete_group_declarations_name_the_affected_files_and_groups() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let declaration = DIRECTIONS.replace("paths = [\"beta/\"]", "paths = [\"beta/\", \"alpha/\"]")
        + "\n[[module]]\nname = \"empty\"\npaths = [\"empty/\"]\n";
    fs::write(root.join("gosanja.toml"), declaration).expect("policy");
    let files = [FILES[0], FILES[1], FILES[3], ("spare", "spare/lib.rs")];
    let current = snapshot(root, "current", &files, Vec::new(), &[]);
    let report = check(root, &current, None, 4);
    let notes = report["rules"][0]["coverage"]["notes"]
        .as_array()
        .expect("coverage notes");
    assert!(notes.iter().any(|note| note
        == &json!({
            "reason":"overlapping-groups", "path":"alpha/lib.rs", "groups":["alpha","beta"]
        })));
    assert!(notes.iter().any(|note| note
        == &json!({
            "reason":"unassigned-file", "path":"spare/lib.rs", "groups":[]
        })));
    assert!(notes.iter().any(|note| note
        == &json!({
            "reason":"empty-group", "groups":["empty"]
        })));
}

#[test]
fn explain_distinguishes_unseen_scope_from_an_unknown_file() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let declaration = r#"
format-version = 1
[scope]
include = ["alpha/"]
[[module]]
name = "alpha"
paths = ["alpha/"]
[[rule]]
name = "directions"
kind = "allowed-dependencies"
group-by = "module"
allowed = []
"#;
    fs::write(root.join("gosanja.toml"), declaration).expect("policy");
    let current = snapshot(root, "current", &[FILES[1]], Vec::new(), &[]);
    let program = |subject| {
        gosanja(
            root,
            &[
                "structure",
                "explain",
                path_text(&current),
                subject,
                "--format",
                "json",
            ],
        )
    };
    let output = program("alpha");
    assert_status(&output, 0);
    let report: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(report["status"], "indeterminate");
    assert_status(&program("alpha/unknown.rs"), 3);
}
