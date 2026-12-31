use serde_json::Value;
use std::fs;
use std::path::Path;

use super::support::{
    CYCLES, DIRECTIONS, FILES, assert_status, explain, gosanja, path_text, reference, snapshot,
};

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
        "sha256:0e8ad53ff300533640904cdad1f423c2b1af49a8846014596f033e137af9c644"
    );
}

#[test]
fn snapshot_config_uses_the_verified_policy_even_outside_the_project() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/snapshot-structure-report");
    let bundle = fixture.join("example.gj");
    let policy = fixture.join("gosanja.toml");
    let archive = path_text(&bundle);
    let missing = gosanja(root, &["structure", "check", archive]);
    assert_status(&missing, 3);
    assert!(String::from_utf8_lossy(&missing.stderr).contains("--snapshot-config"));
    assert_eq!(missing.stdout, b"");
    fs::write(root.join("gosanja.toml"), "invalid local policy").unwrap();
    assert_status(&gosanja(root, &["structure", "check", archive]), 2);
    for args in [
        &["check", archive, "--format", "json"][..],
        &["review", archive],
        &["diagram", archive],
        &["explain", archive, "entry", "--format", "json"],
    ] {
        let invoke = |flags: &[&str]| gosanja(root, &[&["structure"][..], args, flags].concat());
        let stored = invoke(&["--snapshot-config"]);
        let explicit = invoke(&["--config", path_text(&policy)]);
        assert_status(&stored, 0);
        assert_status(&explicit, 0);
        assert_eq!(stored.stdout, explicit.stdout);
        assert_status(
            &invoke(&["--snapshot-config", "--config", path_text(&policy)]),
            2,
        );
    }
    assert_status(
        &gosanja(
            root,
            &[
                "structure",
                "explain",
                "--config-only",
                "entry.rs",
                "--snapshot-config",
            ],
        ),
        2,
    );
    assert_status(&gosanja(root, &["unpack", archive, "--out", "snapshot"]), 0);
    let args = [
        "structure",
        "check",
        "snapshot",
        "--snapshot-config",
        "--timings",
    ];
    let out = gosanja(root, &args);
    assert_status(&out, 0);
    assert!(String::from_utf8_lossy(&out.stdout).contains("rendering"));
    serde_json::from_slice::<Value>(&out.stderr).expect("timings");
    fs::write(root.join("snapshot/gosanja.toml"), DIRECTIONS).unwrap();
    let tampered = gosanja(root, &args);
    assert_status(&tampered, 3);
    assert!(String::from_utf8_lossy(&tampered.stderr).contains("policy-id"));
    assert_eq!(tampered.stdout, b"");
}

#[test]
fn review_can_compare_two_attached_policies_only_when_asked() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/snapshot-structure-report");
    let bundle = fixture.join("example.gj");
    let policy = fixture.join("gosanja.toml");
    let archive = path_text(&bundle);
    let args = ["structure", "review", archive, "--snapshot-config"];
    let review = |flags: &[&str]| gosanja(root, &[args.as_slice(), flags].concat());
    let stored = review(&["--previous", archive, "--previous-snapshot-config"]);
    let explicit = review(&[
        "--previous",
        archive,
        "--previous-config",
        path_text(&policy),
    ]);
    assert_status(&stored, 0);
    assert_status(&explicit, 0);
    assert_eq!(stored.stdout, explicit.stdout);
    assert_status(&review(&["--previous-snapshot-config"]), 2);
    assert_status(
        &review(&[
            "--previous",
            archive,
            "--previous-snapshot-config",
            "--previous-config",
            path_text(&policy),
        ]),
        2,
    );
    assert_status(&gosanja(root, &["unpack", archive, "--out", "old"]), 0);
    fs::write(root.join("old/gosanja.toml"), DIRECTIONS).unwrap();
    assert_status(&review(&["--previous", "old"]), 0);
    let invalid = review(&["--previous", "old", "--previous-snapshot-config"]);
    assert_status(&invalid, 3);
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("policy-id"));
    assert_eq!(invalid.stdout, b"");
}

#[test]
fn snapshot_config_never_falls_back_to_the_working_directory() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    snapshot(root, "bare", FILES, vec![], &[]);
    fs::write(root.join("gosanja.toml"), DIRECTIONS).unwrap();
    for action in ["check", "review"] {
        let out = gosanja(root, &["structure", action, "bare", "--snapshot-config"]);
        assert_status(&out, 3);
        assert!(String::from_utf8_lossy(&out.stderr).contains("no attached"));
        assert_eq!(out.stdout, b"");
    }
}

#[test]
fn a_check_leads_with_the_rule_and_violation_before_allowed_directions() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    snapshot(
        root,
        "candidate",
        &[FILES[0], FILES[1], FILES[3]],
        vec![reference("beta", "alpha", "beta/lib.rs", &[2])],
        &[],
    );
    fs::write(root.join("gosanja.toml"), DIRECTIONS).unwrap();
    let out = gosanja(root, &["structure", "check", "candidate"]);
    assert_status(&out, 1);
    let text = String::from_utf8(out.stdout).unwrap();
    let (findings, _) = text.split_once("current: snapshot").unwrap();
    assert!(findings.contains("directions"));
    assert!(findings.contains("beta/lib.rs:3"));
    assert_eq!(text.matches("forbidden-dependency").count(), 1);
}
