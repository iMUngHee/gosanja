use serde_json::Value;
use serde_json::json;
use std::fs;

use super::support::{
    CYCLES, DIRECTIONS, FILES, WORKSPACE, assert_status, explain, gosanja, path_text, reference,
    report_json, snapshot,
};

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
