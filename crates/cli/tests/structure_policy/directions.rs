use serde_json::json;
use std::fs;
use std::process::{Child, Command, Stdio};

use super::support::{
    DIRECTIONS, FILES, assert_status, check, check_report, evidence_fixture, explain,
    explain_report, gosanja, path_text, reference, snapshot,
};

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

#[test]
fn the_exit_code_is_the_verdict_when_the_reader_closes_stdout() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let snapshot = evidence_fixture(root);
    let snapshot = path_text(&snapshot);
    for args in [
        &["structure", "check", snapshot] as &[&str],
        &["structure", "check", snapshot, "--format", "json"],
        &["structure", "explain", snapshot, "alpha"],
        &["structure", "review", snapshot, "--previous", snapshot],
    ] {
        let read = gosanja(root, args);
        assert!(!read.stdout.is_empty(), "{args:?}");
        let (reader, writer) = std::io::pipe().expect("pipe");
        drop(reader);
        let closed = Command::new(env!("CARGO_BIN_EXE_gosanja"))
            .env_clear()
            .current_dir(root)
            .args(args)
            .stdout(writer)
            .stderr(Stdio::piped())
            .spawn()
            .and_then(Child::wait_with_output)
            .expect("run gosanja");
        assert_eq!(closed.status.code(), read.status.code(), "{args:?}");
        assert_eq!(closed.stderr, read.stderr, "{args:?}");
    }
    assert_status(&gosanja(root, &["structure", "check", snapshot]), 1);
}

#[test]
fn evidence_and_guidance() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let snapshot = evidence_fixture(root);
    let report = check_report(root, &snapshot, None, 1, Some("check-violation.json"));
    assert_eq!(report["format-version"], 2);
    assert_eq!(
        report["inputs"]["current"]["snapshot-id"]
            .as_str()
            .unwrap()
            .len(),
        "sha256:".len() + 64
    );
    assert!(report["rules"][0].get("incoming").is_none());
    assert_eq!(report["rules"][0]["group-by"], "module");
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
    assert!(text.contains("1 more site\n"));
    assert!(!text.contains("0 more sites"));
}

#[test]
fn declared_counts_overlap_and_test_paths_cover_the_full_snapshot() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let declaration = DIRECTIONS
        .replace(
            r#"include = ["."]"#,
            r#"include = ["alpha/", "beta/", "gamma/"]"#,
        )
        .replace(
            r#"to = "beta" },"#,
            r#"to = "beta" }, { from = "alpha", to = "beta", scope = "test" },"#,
        );
    let files = [
        FILES[0],
        FILES[1],
        FILES[3],
        ("alpha_test", "alpha/tests/a.rs"),
        ("outside_test", "elsewhere/tests/b.rs"),
    ];
    let current = snapshot(
        root,
        "current",
        &files,
        vec![
            reference("alpha", "beta", "alpha/lib.rs", &[1, 2]),
            reference("alpha_test", "beta", "alpha/tests/a.rs", &[1, 2]),
            reference("beta", "alpha", "beta/lib.rs", &[2]),
        ],
        &[],
    );
    for (sites, expected) in [("all", 2), ("first", 1)] {
        fs::write(
            root.join("gosanja.toml"),
            declaration.replace(
                r#"reference-site = "all""#,
                &format!(r#"reference-site = "{sites}""#),
            ),
        )
        .expect("policy");
        let report = check(root, &current, None, 1);
        let rule = &report["rules"][0];
        assert_eq!(
            rule["test-file-paths"],
            json!(["alpha/tests/a.rs", "elsewhere/tests/b.rs"])
        );
        assert_eq!(
            rule["directions"]["declared"],
            json!([
                {"from":"alpha","to":"beta","scope":"all","count":2 * expected,"unresolved-count":0,"evidence-held":false},
                {"from":"alpha","to":"beta","scope":"test","count":expected,"unresolved-count":0,"evidence-held":false},
                {"from":"beta","to":"alpha","scope":"test","count":0,"unresolved-count":0,"evidence-held":false},
            ])
        );
        assert_eq!(
            rule["directions"]["observed"][2],
            json!({"from":"beta","to":"alpha","scope":"production","kind":"placed","count":1,"declared":false,"evidence-held":false}),
        );
    }
}
