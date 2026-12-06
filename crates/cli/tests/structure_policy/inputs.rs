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
        "sha256:7a066ff70821393a14a10ef6c54e5b793a65ff57d52038c8f26cfa3ce1708e89"
    );
}
