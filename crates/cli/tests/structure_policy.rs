use std::fs;
use std::io::Write as _;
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

const WORKSPACE: &str = r#"
format-version = 1
[scope]
include = ["."]
[[module]]
name = "alpha"
paths = ["alpha/"]
package = { manager = "cargo", name = "alpha" }
[[module]]
name = "beta"
paths = ["beta/"]
package = { manager = "cargo", name = "beta" }
[[rule]]
name = "workspace"
kind = "allowed-dependencies"
group-by = "workspace-package"
reference-site = "first"
test-site-pattern = '(^|/)tests/'
allowed = [{ from = "alpha", to = "beta" }]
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
        "format":"gosanja-snapshot","schema":"0.9","tool":{"name":"gosanja","version":"0.5.0"},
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
        write_rows(&dir, table, rows);
    }
    assert_status(&gosanja(root, &["validate", path_text(&dir)]), 0);
    dir
}

fn write_rows(dir: &Path, table: &str, rows: &[Value]) {
    use std::fmt::Write as _;
    let mut text = String::new();
    for row in rows {
        writeln!(text, "{row}").expect("row");
    }
    fs::write(dir.join(format!("{table}.jsonl")), text).expect("table");
}

fn update_manifest(dir: &Path, update: impl FnOnce(&mut Value)) {
    let path = dir.join("manifest.json");
    let mut manifest = serde_json::from_slice(&fs::read(&path).expect("manifest")).expect("JSON");
    update(&mut manifest);
    fs::write(path, format!("{manifest}\n")).expect("updated manifest");
}

fn read_rows(dir: &Path, table: &str) -> Vec<Value> {
    fs::read_to_string(dir.join(format!("{table}.jsonl")))
        .expect("table")
        .lines()
        .map(|line| serde_json::from_str(line).expect("row"))
        .collect()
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
    check_report(root, current, previous, code, None)
}

fn check_report(
    root: &Path,
    current: &Path,
    previous: Option<&Path>,
    code: i32,
    golden: Option<&str>,
) -> Value {
    let mut args = vec!["structure", "check", path_text(current), "--format", "json"];
    if let Some(previous) = previous {
        args.extend(["--previous", path_text(previous)]);
    }
    report_json(&gosanja(root, &args), code, golden)
}

fn report_json(output: &Output, status: i32, golden: Option<&str>) -> Value {
    assert_status(output, status);
    if let Some(golden) = golden {
        if let Some(directory) = std::env::var_os("GOSANJA_STRUCTURE_GOLDEN_OUT") {
            let path = PathBuf::from(directory).join(golden);
            fs::File::create_new(path)
                .expect("create capture in scratch directory")
                .write_all(&output.stdout)
                .expect("capture report stdout");
        } else {
            let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/structure-report/expected")
                .join(golden);
            let expected = fs::read_to_string(fixture).expect("read report golden");
            assert_eq!(
                str::from_utf8(&output.stdout).expect("UTF-8 report"),
                expected,
                "{golden}"
            );
        }
    }
    serde_json::from_slice(&output.stdout).expect("JSON result")
}

#[test]
fn workspace_report_separates_internal_and_unresolved_package_evidence() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), WORKSPACE).expect("workspace policy");
    let current = snapshot(
        root,
        "current",
        &[FILES[0], FILES[1], ("tests", "alpha/tests/use.rs")],
        vec![reference("alpha", "beta", "alpha/lib.rs", &[1, 2])],
        &[],
    );
    let external = |manager: &str, package: &str| {
        json!({"key":format!("{manager}:{package}:pending()."),
               "symbol":format!("fixture {manager} {package} 1.0.0 pending()."),
               "package":{"manager":manager,"name":package,"version":"1.0.0"},
               "src":"scip:fixture"})
    };
    write_rows(
        &current,
        "externals",
        &[external("cargo", "beta"), external("npm", "beta")],
    );
    let test_key = "cargo:alpha:tests().";
    let mut entities = read_rows(&current, "entities");
    let test_source = entities
        .iter_mut()
        .find(|row| row["name"] == "tests")
        .expect("test source");
    test_source["key"] = json!(test_key);
    test_source["symbol"] = json!("fixture cargo alpha 1.0.0 tests().");
    entities.sort_by(|a, b| a["key"].as_str().cmp(&b["key"].as_str()));
    write_rows(&current, "entities", &entities);
    let mut relations = read_rows(&current, "relations");
    for (manager, file) in [("cargo", "alpha/tests/use.rs"), ("npm", "alpha/lib.rs")] {
        let mut relation = reference("alpha", "beta", file, &[3, 4]);
        relation["to"] = json!(format!("{manager}:beta:pending()."));
        relations.push(relation);
    }
    let mut test_reference = reference("tests", "beta", "alpha/tests/use.rs", &[4, 5]);
    test_reference["from"] = json!(test_key);
    relations.push(test_reference);
    write_rows(&current, "relations", &relations);
    update_manifest(&current, |m| {
        m["counts"]["relations"] = json!(4);
        m["counts"]["externals"] = json!(2);
    });
    let report = check_report(root, &current, None, 0, Some("check-workspace.json"));
    let workspace = &report["rules"][0]["workspace"];
    assert_eq!(
        workspace["internal"],
        json!([
            {"from":"alpha","to":"beta","scope":"production","count":1,
             "site":{"file":"alpha/lib.rs","line":2},"forbidden":false},
            {"from":"alpha","to":"beta","scope":"test","count":1,
             "site":{"file":"alpha/tests/use.rs","line":5},"forbidden":false},
        ])
    );
    assert_eq!(
        workspace["unresolved-external"],
        json!([{"from":"alpha","to":"beta","scope":"test",
        "count":1,"site":{"file":"alpha/tests/use.rs","line":4},"forbidden":false}])
    );

    let direct = WORKSPACE.to_owned() + "\ntarget-placement = \"direct-definition\"\n";
    fs::write(root.join("gosanja.toml"), direct).expect("direct policy");
    let report = check(root, &current, None, 0);
    assert_eq!(
        report["rules"][0]["workspace"]["unresolved-external"],
        json!([])
    );

    let deny = WORKSPACE.replace(
        "allowed = [{ from = \"alpha\", to = \"beta\" }]",
        "allowed = []",
    );
    fs::write(root.join("gosanja.toml"), deny).expect("deny all");
    let report = check(root, &current, None, 1);
    assert_eq!(
        report["rules"][0]["workspace"]["unresolved-external"][0]["forbidden"],
        true
    );
    relations.retain(|row| row["to"] != key("beta"));
    write_rows(&current, "relations", &relations);
    update_manifest(&current, |m| {
        m["counts"]["relations"] = json!(2);
    });
    let report = check(root, &current, None, 0);
    assert_eq!(report["rules"][0]["workspace"]["internal"], json!([]));
    assert_eq!(
        report["rules"][0]["workspace"]["unresolved-external"][0]["forbidden"],
        true
    );
}

#[test]
fn workspace_report_locates_omitted_packages_and_held_observations() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), WORKSPACE).expect("workspace policy");
    let current = snapshot(
        root,
        "current",
        &[FILES[0], FILES[1], ("omitted", "alpha/nested/lib.rs")],
        vec![],
        &[json!({"gap":"source-unavailable","file":"beta/missing.rs","src":"scip:fixture"})],
    );
    let report = check_report(root, &current, None, 4, Some("check-workspace-held.json"));
    let workspace = &report["rules"][0]["workspace"];
    assert_eq!(
        workspace["undeclared-packages"],
        json!([{"manager":"cargo","name":"omitted",
        "site":{"file":"alpha/nested/lib.rs","line":1}}])
    );
    assert_eq!(
        workspace["holds"],
        json!([{"reason":"missing-observation",
        "path":"beta/missing.rs","record":{"file":"gaps.jsonl","line":1},
        "gap":"source-unavailable"}])
    );
}

#[test]
fn workspace_report_preserves_relations_without_sites_as_holds() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), WORKSPACE).expect("workspace policy");
    let current = snapshot(
        root,
        "current",
        &[FILES[0], FILES[1]],
        vec![reference("alpha", "beta", "alpha/lib.rs", &[])],
        &[],
    );
    let report = check(root, &current, None, 0);
    assert_eq!(
        report["rules"][0]["workspace"]["holds"],
        json!([{
            "reason":"reference-site-unavailable",
            "record":{"file":"relations.jsonl","line":1}
        }])
    );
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
    let observed = check_report(root, &complete, None, 0, Some("check-pass.json"));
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
    let report = check_report(root, &partial, None, 4, Some("check-held-directions.json"));
    assert_eq!(report["status"], "indeterminate");
    let held = &report["rules"][0]["coverage"]["held"];
    assert_eq!(held["count"], 3);
    assert_eq!(held["incident"], json!(["beta"]));
    assert_eq!(
        held["except"],
        json!([{"from":"alpha","to":"beta","scope":"all"}])
    );
    assert_eq!(
        held["test-permitted"],
        json!([{"from":"beta","to":"alpha","scope":"test"}])
    );
    let affected: Vec<_> = ["alpha", "beta", "gamma"]
        .into_iter()
        .flat_map(|from| {
            ["alpha", "beta", "gamma"]
                .into_iter()
                .map(move |to| (from, to))
        })
        .filter(|(from, to)| {
            from != to
                && (held["incident"] == json!([from]) || held["incident"] == json!([to]))
                && held["except"] != json!([{"from":from,"to":to,"scope":"all"}])
        })
        .map(|(from, to)| {
            (
                from,
                to,
                if held["test-permitted"] == json!([{"from":from,"to":to,"scope":"test"}]) {
                    "production"
                } else {
                    "all"
                },
            )
        })
        .collect();
    assert_eq!(
        affected,
        [
            ("beta", "alpha", "production"),
            ("beta", "gamma", "all"),
            ("gamma", "beta", "all")
        ]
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
    assert_eq!(report["rules"][0]["coverage"]["held"], *held);
    let explain = explain(root, &partial, "gamma");
    let held = &explain["rules"][0]["coverage"]["held"];
    assert_eq!(held["count"], 2);
    assert_eq!(held["touching"], json!(["gamma"]));
    assert!(held.get("except").is_none());
    assert!(held.get("test-permitted").is_none());
    let production = DIRECTIONS.replace("reference-site", "exclude-tests = true\nreference-site");
    fs::write(root.join("gosanja.toml"), production).expect("production policy");
    let report = check(root, &partial, None, 4);
    let held = &report["rules"][0]["coverage"]["held"];
    assert_eq!(held["count"], 3);
    assert_eq!(held["only-production"], true);
    assert!(held.get("test-permitted").is_none());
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
    let report = check_report(root, &after, Some(&before), 0, Some("check-cycle.json"));
    let comparison = &report["rules"][0]["comparison"];
    assert_eq!(
        comparison["added-components"],
        json!([["delta/lib.rs", "gamma/lib.rs"]])
    );
    assert_eq!(
        comparison["removed-components"],
        json!([["alpha/lib.rs", "beta/lib.rs"]])
    );
    assert_eq!(
        check_report(root, &after, None, 4, Some("check-held.json"))["status"],
        "indeterminate"
    );
    update_manifest(&before, |manifest| {
        manifest["scopes"][0]["indexers"][0]["version"] = json!("2.0.0");
    });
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
    let report = check_report(
        root,
        &before,
        Some(&after),
        1,
        Some("check-cycle-regression.json"),
    );
    let violation = &report["rules"][0]["violations"][0];
    assert_eq!(violation["kind"], "cycle-regression");
    assert_eq!(violation["remaining-cycle-edges"], 0);
    let cycle = violation["cycle"].as_array().expect("cycle evidence");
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
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("line ") && stderr.contains("column "),
            "{stderr}"
        );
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
        report["rules"][0]["coverage"]["held"]["test-permitted"]
            .as_array()
            .expect("test-permitted")
            .contains(&json!({"from": "beta", "to": "alpha", "scope": "test"}))
    );
}

fn evidence_fixture(root: &Path) -> PathBuf {
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    snapshot(
        root,
        "current",
        &[FILES[0], FILES[1], FILES[3]],
        vec![
            reference("gamma", "alpha", "gamma/lib.rs", &[1, 2, 3, 4]),
            reference("gamma", "beta", "gamma/lib.rs", &[5]),
        ],
        &[
            json!({"gap":"unattributed-references","file":"beta/lib.rs","count":12,"src":"core:reference-in-body"}),
        ],
    )
}

#[test]
fn evidence_and_guidance() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let snapshot = evidence_fixture(root);
    let report = check_report(root, &snapshot, None, 1, Some("check-violation.json"));
    assert!(report["inputs"]["current"].get("snapshot-id").is_none());
    assert!(report["rules"][0].get("incoming").is_none());
    assert!(report["rules"][0].get("group-by").is_none());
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
        "declared paths: alpha/",
        "alpha/lib.rs",
        "1 files, 1 groups, 1 observed pairs",
        "alpha -> beta",
        "gamma -> alpha",
        "gamma/lib.rs:2",
    ] {
        assert!(guide.contains(expected), "{expected} is missing in {guide}");
    }
    assert!(!guide.contains("more incoming directions"));
    let report = explain_report(
        root,
        &snapshot,
        "alpha/lib.rs",
        Some("explain-snapshot.json"),
    );
    assert_eq!(report["status"], "violation");
    assert_eq!(report["modules"][0]["name"], "alpha");
    assert_eq!(report["modules"][0]["paths"], json!(["alpha/"]));
    assert_eq!(report["modules"][0]["files"], json!(["alpha/lib.rs"]));
    assert_eq!(report["rules"][0]["coverage"]["files"], 1);
    assert_eq!(report["rules"][0]["coverage"]["gap-rows"], json!({}));
    assert_eq!(report["rules"][0]["group-by"], "module");
    assert_eq!(report["rules"][0]["reference-site"], "all");
    assert_eq!(report["rules"][0]["remaining-incoming"], 0);
    assert_eq!(
        report["rules"][0]["incoming"],
        json!([{
            "from": "gamma",
            "to": "alpha",
            "sites": [
                {"file": "gamma/lib.rs", "line": 2},
                {"file": "gamma/lib.rs", "line": 3},
                {"file": "gamma/lib.rs", "line": 4}
            ],
            "remaining-sites": 1
        }])
    );
    assert_eq!(
        report["rules"][0]["violations"]
            .as_array()
            .expect("local violations")
            .len(),
        1
    );
    let text = gosanja(
        root,
        &["structure", "explain", path_text(&snapshot), "gamma"],
    );
    assert_status(&text, 0);
    assert!(
        String::from_utf8_lossy(&text.stdout)
            .contains("incoming dependencies (group-by module, reference-site all):\n    none\n")
    );
    assert_eq!(
        explain(root, &snapshot, "gamma")["rules"][0]["incoming"],
        json!([])
    );
}

#[test]
fn violating_check_is_deterministic_in_text_and_json() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let snapshot = evidence_fixture(root);
    for format in ["text", "json"] {
        let args = [
            "structure",
            "check",
            path_text(&snapshot),
            "--format",
            format,
        ];
        let output = gosanja(root, &args);
        assert_status(&output, 1);
        assert_eq!(output.stdout, gosanja(root, &args).stdout);
    }
}

#[test]
fn check_keeps_production_and_test_violation_sites_separate() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    let path = snapshot(
        root,
        "mixed-sites",
        &[
            FILES[0],
            FILES[1],
            FILES[3],
            ("gamma_test", "gamma/tests/probe.rs"),
        ],
        vec![
            reference("gamma", "alpha", "gamma/lib.rs", &[1, 2, 3, 4]),
            reference("gamma_test", "alpha", "gamma/tests/probe.rs", &[2]),
        ],
        &[],
    );
    let report = check(root, &path, None, 1);
    let rows = report["rules"][0]["violations"]
        .as_array()
        .expect("violations");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["scope"], "production");
    assert_eq!(
        rows[0]["sites"],
        json!([
            {"file": "gamma/lib.rs", "line": 2},
            {"file": "gamma/lib.rs", "line": 3},
            {"file": "gamma/lib.rs", "line": 4}
        ])
    );
    assert_eq!(rows[0]["remaining-sites"], 1);
    assert_eq!(rows[1]["scope"], "test");
    assert_eq!(
        rows[1]["sites"],
        json!([{"file": "gamma/tests/probe.rs", "line": 3}])
    );
    let text = gosanja(root, &["structure", "check", path_text(&path)]);
    assert_status(&text, 1);
    let text = String::from_utf8_lossy(&text.stdout);
    assert!(text.contains("gamma -> alpha (production)"));
    assert!(text.contains("1 more sites"));
    assert!(!text.contains("0 more sites"));
}

#[test]
fn config_only_explains_declared_paths_without_a_snapshot() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let policy = DIRECTIONS.replace(
        "include = [\".\"]",
        "include = [\"alpha/\", \"beta/\", \"unassigned/\"]\nexclude = [\"beta/ignored/\", \"outside/\"]",
    );
    fs::write(root.join("gosanja.toml"), policy).expect("policy");
    let config_only = |path: &str, golden| {
        let output = gosanja(
            root,
            &[
                "structure",
                "explain",
                "--config-only",
                path,
                "--format",
                "json",
            ],
        );
        report_json(&output, 0, golden)
    };
    let report = config_only("alpha/new.rs", Some("explain-config-included.json"));
    assert_eq!(report["format-version"], 1);
    assert_eq!(report["mode"], "config-only");
    assert_eq!(report["subject"], "alpha/new.rs");
    assert_eq!(report["policy-scope"], "included");
    assert!(report.get("scope").is_none());
    assert_eq!(report["modules"][0]["name"], "alpha");
    assert_eq!(report["rules"][0]["membership"], json!(["alpha"]));
    assert_eq!(
        report["rules"][0]["allowed"],
        json!([
            {"from": "alpha", "to": "beta", "scope": "all"},
            {"from": "beta", "to": "alpha", "scope": "test"}
        ])
    );
    for key in ["status", "inputs", "coverage", "incoming"] {
        assert!(report.get(key).is_none(), "unexpected {key}");
        assert!(report["rules"][0].get(key).is_none(), "unexpected {key}");
    }
    let unmatched = config_only("unassigned/file.rs", None);
    assert_eq!(unmatched["policy-scope"], "included");
    assert_eq!(unmatched["rules"][0]["membership"], json!([]));
    assert_eq!(unmatched["rules"][0]["allowed"], json!([]));
    let excluded = config_only("beta/ignored/file.rs", Some("explain-config-excluded.json"));
    assert_eq!(excluded["policy-scope"], "excluded");
    assert_eq!(excluded["rules"][0]["membership"], json!([]));
    assert_eq!(excluded["rules"][0]["allowed"], json!([]));
    let outside = config_only("outside/file.rs", Some("explain-config-not-included.json"));
    assert_eq!(outside["policy-scope"], "not-included");
    assert_eq!(outside["rules"][0]["membership"], json!([]));

    let text = gosanja(
        root,
        &["structure", "explain", "--config-only", "alpha/new.rs"],
    );
    assert_status(&text, 0);
    let text = String::from_utf8(text.stdout).expect("declaration text");
    assert!(text.contains("declared paths: alpha/"));
    assert!(text.contains("membership: alpha"));
    assert!(text.contains("allowed: alpha -> beta (all)"));
    let unmatched = gosanja(
        root,
        &[
            "structure",
            "explain",
            "--config-only",
            "unassigned/file.rs",
        ],
    );
    assert_status(&unmatched, 0);
    assert!(String::from_utf8_lossy(&unmatched.stdout).contains("no declared membership"));

    fs::write(root.join("gosanja.toml"), WORKSPACE).expect("workspace policy");
    let workspace = config_only("alpha/new.rs", Some("explain-config-workspace.json"));
    assert_eq!(
        workspace["modules"][0]["package"],
        json!({"manager":"cargo","name":"alpha"})
    );
    assert_eq!(workspace["rules"][0]["group-by"], "workspace-package");
    assert!(workspace["rules"][0].get("membership").is_none());
}

#[test]
fn config_only_validates_arguments_and_keeps_config_errors() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    for args in [
        &["check", "--config-only", "alpha/lib.rs"][..],
        &["explain", "snapshot", "--config-only", "alpha/lib.rs"],
        &[
            "explain",
            "--previous",
            "snapshot",
            "--config-only",
            "alpha/lib.rs",
        ],
        &["explain", "--config-only", "../alpha/lib.rs"],
        &["explain", "--config-only", "/alpha/lib.rs"],
        &[
            "explain",
            "--config-only",
            "alpha/lib.rs",
            "--timings",
            "--timings",
        ],
    ] {
        let command: Vec<_> = std::iter::once("structure")
            .chain(args.iter().copied())
            .collect();
        assert_status(&gosanja(root, &command), 2);
    }
    let args = ["structure", "explain", "--config-only", "alpha/lib.rs"];
    assert_status(&gosanja(root, &args), 3);
    fs::write(root.join("gosanja.toml"), "bad declaration").expect("policy");
    assert_status(&gosanja(root, &args), 2);
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    for (path, diagnostic) in [
        ("alpha", "use snapshot explain for a declared module"),
        ("src/", "file path without a trailing slash"),
    ] {
        let output = gosanja(root, &["structure", "explain", "--config-only", path]);
        assert_status(&output, 2);
        assert!(String::from_utf8_lossy(&output.stderr).contains(diagnostic));
    }
}

#[test]
fn incoming_directions_are_bounded_and_respect_first_site() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let policy = CYCLES.replace("reference-site = \"all\"", "reference-site = \"first\"");
    fs::write(root.join("gosanja.toml"), policy).expect("policy");
    let sources: Vec<_> = (0..22)
        .map(|n| (format!("source{n:02}"), format!("source{n:02}/lib.rs")))
        .collect();
    let mut files = vec![FILES[0]];
    files.extend(
        sources
            .iter()
            .map(|(name, file)| (name.as_str(), file.as_str())),
    );
    let relations = sources
        .iter()
        .map(|(name, file)| reference(name, "alpha", file, &[2, 3]))
        .collect();
    let snapshot = snapshot(root, "bounds", &files, relations, &[]);
    let report = explain(root, &snapshot, "alpha/lib.rs");
    let rule = &report["rules"][0];
    assert_eq!(rule["group-by"], "file");
    assert_eq!(rule["reference-site"], "first");
    assert_eq!(rule["remaining-incoming"], 2);
    let incoming = rule["incoming"].as_array().expect("incoming directions");
    assert_eq!(incoming.len(), 20);
    assert_eq!(incoming[0]["from"], "source00/lib.rs");
    assert_eq!(incoming[19]["from"], "source19/lib.rs");
    assert_eq!(incoming[0]["to"], "alpha/lib.rs");
    assert_eq!(incoming[0]["remaining-sites"], 0);
    assert_eq!(
        incoming[0]["sites"],
        json!([{"file": "source00/lib.rs", "line": 3}])
    );
    let text = gosanja(
        root,
        &["structure", "explain", path_text(&snapshot), "alpha/lib.rs"],
    );
    assert_status(&text, 0);
    assert!(String::from_utf8_lossy(&text.stdout).contains("2 more incoming directions"));
}

#[test]
fn snapshot_identity_covers_relations_and_timings_keep_check_stdout() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    let make_snapshot = |name, line| {
        snapshot(
            root,
            name,
            &FILES[..2],
            vec![reference("alpha", "beta", "alpha/lib.rs", &[line])],
            &[],
        )
    };
    let first = make_snapshot("first", 1);
    let copy = make_snapshot("copy", 1);
    let changed = make_snapshot("changed", 2);
    let guide = explain(root, &first, "beta");
    let input = &guide["inputs"]["current"];
    let id = input["snapshot-id"].as_str().expect("snapshot id");
    assert_eq!(id.strip_prefix("sha256:").expect("digest prefix").len(), 64);
    assert_eq!(explain(root, &copy, "beta"), guide);
    assert_ne!(
        explain(root, &changed, "beta")["inputs"]["current"]["snapshot-id"],
        id
    );

    let args = ["structure", "check", path_text(&first), "--format", "json"];
    let plain = gosanja(root, &args);
    let timed_args: Vec<_> = args.into_iter().chain(["--timings"]).collect();
    let timed = gosanja(root, &timed_args);
    assert_status(&plain, 4);
    assert_status(&timed, 4);
    assert_eq!(plain.stdout, timed.stdout);
    assert_eq!(plain.stderr.as_slice(), b"");
    let timings: Value = serde_json::from_slice(&timed.stderr).expect("timings JSON");
    assert_eq!(timings["format-version"], 1);
    assert_eq!(timings["current"]["input"]["snapshot-id"], id);
    let phases = [
        &timings["policy-us"],
        &timings["current"]["read-us"],
        &timings["current"]["validate-us"],
        &timings["current"]["hash-us"],
        &timings["evaluate-us"],
        &timings["write-report-us"],
    ];
    let measured: u64 = phases
        .iter()
        .map(|phase| phase.as_u64().expect("microseconds"))
        .sum();
    assert!(timings["total-us"].as_u64().expect("total microseconds") >= measured);
    assert!(timings.get("previous").is_none());

    let config = gosanja(
        root,
        &[
            "structure",
            "explain",
            "--config-only",
            "alpha/lib.rs",
            "--timings",
        ],
    );
    assert_status(&config, 0);
    let timings: Value = serde_json::from_slice(&config.stderr).expect("config timings");
    assert!(timings.get("current").is_none());
    assert!(timings["evaluate-us"].is_u64());
}

#[test]
fn snapshot_identity_matches_the_rust_basic_golden_digest() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), CYCLES).expect("policy");
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/rust-basic/expected");
    let report = explain(root, &golden, "src/lib.rs");
    assert!(report.get("modules").is_none());
    assert_eq!(
        report["inputs"]["current"]["snapshot-id"],
        "sha256:ee98829d4d2cad6b8a4b26a846a940b02a9e7c6ea8d29ba9d0b956beb88765ab"
    );
}

fn explain(root: &Path, snapshot: &Path, subject: &str) -> Value {
    explain_report(root, snapshot, subject, None)
}

fn explain_report(root: &Path, snapshot: &Path, subject: &str, golden: Option<&str>) -> Value {
    let output = gosanja(
        root,
        &[
            "structure",
            "explain",
            path_text(snapshot),
            subject,
            "--format",
            "json",
        ],
    );
    report_json(&output, 0, golden)
}

#[test]
fn an_unassigned_file_does_not_hold_declared_directions() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    let current = snapshot(
        root,
        "current",
        FILES,
        vec![
            reference("delta", "alpha", "delta/lib.rs", &[1, 2]),
            reference("alpha", "delta", "alpha/lib.rs", &[1, 2]),
        ],
        &[],
    );
    let report = check(root, &current, None, 0);
    let coverage = &report["rules"][0]["coverage"];
    assert_eq!(coverage["held"]["count"], 0);
    assert!(
        coverage["notes"]
            .as_array()
            .expect("notes")
            .contains(&json!({
                "reason":"unassigned-file", "path":"delta/lib.rs", "groups":[]
            }))
    );
}

#[test]
fn missing_file_holds_are_compact() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let policy = CYCLES
        .replace("no-cycle-regression", "allowed-dependencies")
        .replace(
            "non-increasing = [\"nodes-in-cycles\", \"edges-in-cycles\"]",
            "allowed = []",
        );
    fs::write(root.join("gosanja.toml"), policy).expect("policy");
    let names: Vec<_> = (0..300)
        .map(|i| (format!("m{i}"), format!("src/m{i}.rs")))
        .collect();
    let files: Vec<_> = names
        .iter()
        .map(|(name, file)| (name.as_str(), file.as_str()))
        .collect();
    let gaps: Vec<_> = (0..20)
        .map(|i| {
            json!({
                "gap":"source-unavailable","file":format!("src/missing{i:02}.rs"),"src":"scip:fixture"
            })
        })
        .collect();
    let current = snapshot(root, "current", &files, Vec::new(), &gaps);
    let report = check(root, &current, None, 4);
    let held = &report["rules"][0]["coverage"]["held"];
    assert_eq!(held["count"], 12380);
    assert_eq!(
        held["incident"].as_array().expect("incident files").len(),
        20
    );
    assert!(held.to_string().len() < 1000);
    let explain = explain(root, &current, "src/m0.rs");
    assert_eq!(explain["rules"][0]["coverage"]["held"]["count"], 40);
    assert_eq!(
        explain["rules"][0]["coverage"]["held"]["touching"],
        json!(["src/m0.rs"])
    );
}

#[test]
fn places_rust_basic_virtual_container_from_its_child() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/rust-basic/expected");
    let relay = DIRECTIONS
        .replace("alpha/", "src/lib.rs")
        .replace("beta/", "src/views.rs")
        .replace("[[module]]\nname = \"gamma\"\npaths = [\"gamma/\"]\n", "")
        .replace(
            ", { from = \"beta\", to = \"alpha\", scope = \"test\" }",
            "",
        );
    fs::write(root.join("gosanja.toml"), &relay).expect("module policy");
    let report = check(root, &golden, None, 0);
    assert_eq!(report["rules"][0]["coverage"]["held"]["count"], 0);
    fs::write(
        root.join("gosanja.toml"),
        relay
            .replace("group-by = \"module\"", "group-by = \"file\"")
            .replace(
                "from = \"alpha\", to = \"beta\"",
                "from = \"src/lib.rs\", to = \"src/views.rs\"",
            ),
    )
    .expect("file policy");
    assert_eq!(
        check(root, &golden, None, 0)["rules"][0]["coverage"]["held"]["count"],
        0
    );
}

#[test]
fn groups_an_exact_file_and_directory_prefix_without_hiding_the_file_cycle() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [
        ("foo", "src/foo.rs"),
        ("part", "src/foo/part.rs"),
        ("other", "src/foobar/other.rs"),
    ];
    let previous = snapshot(root, "previous", &files, Vec::new(), &[]);
    let current = snapshot(
        root,
        "current",
        &files,
        vec![
            reference("foo", "part", "src/foo.rs", &[1]),
            reference("part", "foo", "src/foo/part.rs", &[2]),
        ],
        &[],
    );
    let modules = r#"
[[module]]
name = "foo"
paths = ["src/foo.rs", "src/foo/"]
[[module]]
name = "other"
paths = ["src/foobar/"]
"#;
    fs::write(
        root.join("gosanja.toml"),
        CYCLES.replace("group-by = \"file\"", "group-by = \"module\"") + modules,
    )
    .expect("module policy");
    let report = check(root, &current, Some(&previous), 0);
    assert_eq!(
        report["rules"][0]["comparison"]["added-components"],
        json!([])
    );
    assert_eq!(
        explain(root, &current, "foo")["modules"][0]["files"],
        json!(["src/foo.rs", "src/foo/part.rs"])
    );

    fs::write(root.join("gosanja.toml"), CYCLES).expect("file policy");
    let report = check(root, &current, Some(&previous), 1);
    assert_eq!(
        report["rules"][0]["comparison"]["added-components"],
        json!([["src/foo.rs", "src/foo/part.rs"]])
    );
}

#[test]
fn workspace_placement_uses_endpoint_identity_and_first_site() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let policy = DIRECTIONS
        .replace("group-by = \"module\"", "group-by = \"workspace-package\"")
        .replace(
            "paths = [\"alpha/\"]",
            "paths = [\"alpha/\"]\npackage = {manager = \"cargo\", name = \"beta\"}",
        )
        .replace(
            "paths = [\"beta/\"]",
            "paths = [\"beta/\"]\npackage = {manager = \"cargo\", name = \"alpha\"}",
        )
        .replace(
            "paths = [\"gamma/\"]",
            "paths = [\"gamma/\"]\npackage = {manager = \"cargo\", name = \"gamma\"}",
        )
        .replace("reference-site = \"all\"", "reference-site = \"first\"");
    fs::write(root.join("gosanja.toml"), &policy).expect("workspace policy");
    let current = snapshot(
        root,
        "current",
        &[FILES[0], FILES[1], FILES[3]],
        vec![
            reference("beta", "alpha", "beta/lib.rs", &[1, 2]),
            reference("alpha", "beta", "alpha/lib.rs", &[1, 2]),
        ],
        &[],
    );
    let first = check(root, &current, None, 1);
    let edges = first["rules"][0]["violations"]
        .as_array()
        .expect("violations");
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0]["from"], "beta");
    assert_eq!(edges[0]["to"], "alpha");
    assert_eq!(
        edges[0]["sites"],
        json!([{"file":"alpha/lib.rs", "line":2}])
    );
    fs::write(
        root.join("gosanja.toml"),
        policy.replace("reference-site = \"first\"", "reference-site = \"all\""),
    )
    .expect("all sites");
    let all = check(root, &current, None, 1);
    assert_eq!(
        all["rules"][0]["violations"][0]["sites"]
            .as_array()
            .expect("sites")
            .len(),
        2
    );
    let exclude = policy.replace(
        "include = [\".\"]",
        "include = [\".\"]\nexclude = [\"alpha/\"]",
    );
    fs::write(root.join("gosanja.toml"), exclude).expect("excluded target path");
    assert_eq!(
        check(root, &current, None, 4)["rules"][0]["coverage"]["observed-pairs"],
        0
    );
}

#[test]
fn filters_sites_and_test_ancestors_with_observed_syntax() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let policy = DIRECTIONS.replace("test-site-pattern",
        "exclude-tests = true\ntest-attribute-pattern = '^#\\[(test|cfg\\(test\\))\\]$'\ntest-entity-and-ancestors = true\ntest-site-pattern");
    fs::write(root.join("gosanja.toml"), &policy).expect("policy");
    let mut child = reference("beta", "alpha", "beta/lib.rs", &[2]);
    child["from"] = json!("cargo:beta:beta().child().");
    let current = snapshot(
        root,
        "current",
        &[FILES[0], FILES[1], FILES[3], ("site", "beta/tests/site.rs")],
        vec![],
        &[],
    );
    let mut entities = read_rows(&current, "entities");
    let mut nested = entities[1].clone();
    nested["key"] = child["from"].clone();
    nested["symbol"] = json!("fixture cargo beta 1.0.0 beta().child().");
    nested["parent"] = json!(key("beta"));
    nested["def"]["name"] = json!([2, 0, 2, 1]);
    nested["def"].as_object_mut().expect("def").remove("body");
    nested["def"]
        .as_object_mut()
        .expect("def")
        .remove("body_src");
    entities.insert(2, nested);
    write_rows(&current, "entities", &entities);
    write_rows(
        &current,
        "relations",
        &[
            child,
            reference("site", "alpha", "beta/tests/site.rs", &[2]),
        ],
    );
    write_rows(
        &current,
        "syntax",
        &[
            json!({"key":key("beta"),"attributes":["#[ cfg( test ) ]"],"src":"adapter:fixture/syntax"}),
        ],
    );
    update_manifest(&current, |m| {
        m["counts"]["entities"] = json!(5);
        m["counts"]["relations"] = json!(2);
        m["counts"]["syntax"] = json!(1);
        m["scopes"][0]["layers"]["syntax"] = json!("present");
    });
    assert_eq!(
        check(root, &current, None, 0)["rules"][0]["coverage"]["observed-pairs"],
        0
    );
    fs::write(
        root.join("gosanja.toml"),
        policy.replace(
            "test-entity-and-ancestors = true",
            "test-entity-and-ancestors = false",
        ),
    )
    .expect("no ancestor filter");
    let report = check(root, &current, None, 1);
    assert_eq!(
        report["rules"][0]["violations"][0]["sites"],
        json!([{"file":"beta/lib.rs","line":3}])
    );
}

#[test]
fn base_failure_and_position_loss_have_different_scope() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    let current = snapshot(
        root,
        "current",
        &[FILES[0], FILES[1], FILES[3]],
        vec![],
        &[
            json!({"gap":"position-out-of-range", "layer":"base", "file":"beta/lib.rs", "count":2, "src":"adapter:fixture/base"}),
        ],
    );
    let report = check(root, &current, None, 4);
    assert_eq!(report["rules"][0]["coverage"]["held"]["count"], 2);
    assert_eq!(
        report["rules"][0]["coverage"]["held"]["outgoing"],
        json!(["beta"])
    );
    update_manifest(&current, |m| {
        m["scopes"][0]["layers"]["base"] = json!("failed");
    });
    let report = check(root, &current, None, 4);
    assert_eq!(report["rules"][0]["coverage"]["held"]["count"], 5);
    let term = gosanja(root, &["structure", "check", path_text(&current)]);
    assert_status(&term, 4);
    let term = String::from_utf8(term.stdout).expect("text");
    assert!(term.contains("base failed"));
    assert!(term.contains("(position-out-of-range) base"));
}

#[test]
fn scope_path_respects_a_directory_boundary_and_documented_policies_parse() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = snapshot(
        root,
        "current",
        &[("inside", "src/lib.rs"), ("outside", "src-copy/lib.rs")],
        vec![reference("inside", "outside", "src/lib.rs", &[2])],
        &[],
    );
    let policy = CYCLES
        .replace("no-cycle-regression", "allowed-dependencies")
        .replace(
            "non-increasing = [\"nodes-in-cycles\", \"edges-in-cycles\"]",
            "allowed = []",
        )
        .replace("include = [\".\"]", "include = [\"src/\"]");
    fs::write(root.join("gosanja.toml"), policy).expect("scoped policy");
    let report = check(root, &current, None, 0);
    assert_eq!(report["rules"][0]["coverage"]["files"], 1);
    assert_eq!(report["rules"][0]["coverage"]["excluded-files"], 1);
    let docs = include_str!("../../../docs/structure-policy.md");
    let cycles = docs
        .split_once("```toml\n")
        .expect("example")
        .1
        .split_once("```")
        .expect("fence")
        .0;
    for policy in [include_str!("../../../gosanja.toml"), cycles] {
        fs::write(root.join("gosanja.toml"), policy).expect("documented policy");
        let output = gosanja(root, &["structure", "check", "unread-snapshot"]);
        assert_status(&output, 3);
    }
}

fn collision_snapshot(root: &Path) -> PathBuf {
    let current = snapshot(
        root,
        "current",
        &[FILES[0], FILES[1], FILES[3]],
        vec![],
        &[],
    );
    let mut entities = read_rows(&current, "entities");
    entities[1]["kind"] = json!("rust:module");
    let mut left = entities[0].clone();
    let group_key = key("alpha");
    left["key"] = json!(format!("{group_key}~1"));
    left["member_of"] = json!(group_key);
    let mut right = left.clone();
    right["key"] = json!(format!("{group_key}~2"));
    right["def"]["file"] = json!("beta/lib.rs");
    right["def"]["name"] = json!([1, 0, 1, 1]);
    right["def"].as_object_mut().expect("def").remove("body");
    right["def"]
        .as_object_mut()
        .expect("def")
        .remove("body_src");
    entities[0].as_object_mut().expect("entity").remove("def");
    entities[0].as_object_mut().expect("entity").remove("kind");
    entities[0]["group"] = json!(true);
    entities[0]["src"] = json!("core:identity");
    entities.splice(1..1, [left, right]);
    write_rows(&current, "entities", &entities);
    write_rows(
        &current,
        "relations",
        &[
            reference("gamma", "alpha", "gamma/lib.rs", &[2, 3]),
            reference("gamma", "beta", "gamma/lib.rs", &[4]),
        ],
    );
    write_rows(
        &current,
        "gaps",
        &[json!({"gap":"symbol-collision",
        "keys":[group_key,format!("{group_key}~1"),format!("{group_key}~2")],"src":"core:identity"})],
    );
    update_manifest(&current, |m| {
        m["counts"]["entities"] = json!(5);
        m["counts"]["relations"] = json!(2);
        m["counts"]["gaps"] = json!(1);
    });
    current
}

#[test]
fn collision_candidates_hold_only_their_directions_and_aggregate_sites() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = collision_snapshot(root);
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    let report = check(root, &current, None, 1);
    let coverage = &report["rules"][0]["coverage"];
    assert_eq!(coverage["held"]["count"], 2);
    assert_eq!(
        coverage["held"]["pairs"],
        json!([
        {"from":"gamma","to":"alpha","scope":"all"},
        {"from":"gamma","to":"beta","scope":"all"}])
    );
    assert_eq!(
        coverage["notes"],
        json!([{
            "reason":"reference-placement-unavailable","path":"gamma/lib.rs",
            "groups":["alpha","beta","gamma"],"occurrences":2
        }])
    );
    let focused = explain(root, &current, "alpha");
    let held = &focused["rules"][0]["coverage"]["held"];
    assert_eq!(held["count"], 1);
    assert_eq!(
        held["pairs"],
        json!([{"from":"gamma","to":"alpha","scope":"all"}])
    );
    let production = DIRECTIONS.replace("reference-site", "exclude-tests = true\nreference-site");
    fs::write(root.join("gosanja.toml"), production).expect("production policy");
    let focused = explain(root, &current, "alpha");
    assert_eq!(
        focused["rules"][0]["coverage"]["held"]["pairs"],
        json!([{"from":"gamma","to":"alpha","scope":"production"}])
    );
}

#[test]
fn compact_selection_combines_directory_gaps_and_candidate_directions() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = collision_snapshot(root);
    let allowed = DIRECTIONS.replace(
        "allowed = [",
        "allowed = [{ from = \"gamma\", to = \"alpha\" }, { from = \"alpha\", to = \"gamma\" }, ",
    );
    fs::write(root.join("gosanja.toml"), allowed).expect("policy");
    let mut gaps = read_rows(&current, "gaps");
    gaps.insert(
        0,
        json!({"gap":"source-unavailable","file":"beta/missing.rs","src":"scip:fixture"}),
    );
    write_rows(&current, "gaps", &gaps);
    update_manifest(&current, |m| {
        m["counts"]["gaps"] = json!(2);
    });
    let report = check(root, &current, None, 1);
    let held = &report["rules"][0]["coverage"]["held"];
    assert_eq!(held["count"], 3);
    assert!(held.get("pairs").is_none());
    assert_eq!(
        held["except"],
        json!([{"from":"alpha","to":"beta","scope":"all"}])
    );
}

#[test]
fn direct_placement_and_excluded_kinds_filter_targets() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = collision_snapshot(root);
    let direct = DIRECTIONS.replace(
        "reference-site = \"all\"",
        "reference-site = \"all\"\ntarget-placement = \"direct-definition\"",
    );
    fs::write(root.join("gosanja.toml"), &direct).expect("direct definitions");
    let report = check(root, &current, None, 1);
    assert_eq!(report["rules"][0]["coverage"]["held"]["count"], 0);
    assert_eq!(
        report["rules"][0]["coverage"]["notes"][0]["reason"],
        "no-direct-definition"
    );
    assert_eq!(report["rules"][0]["coverage"]["notes"][0]["occurrences"], 1);
    fs::write(
        root.join("gosanja.toml"),
        direct + "\nexclude-target-kinds = [\"rust:module\"]\n",
    )
    .expect("excluded kind");
    let report = check(root, &current, None, 0);
    assert_eq!(report["rules"][0]["coverage"]["observed-pairs"], 0);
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
