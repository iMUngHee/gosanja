//! Exercise the public commands against both the repository and a tiny Cargo test target.
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn run(dir: &Path, args: &[&str], code: i32) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_cycles"))
        .current_dir(dir)
        .args(args)
        .args(["--format", "json"])
        .env_remove("CARGO_TARGET_DIR")
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(code),
        "{args:?}\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if code == 2 {
        assert!(out.stdout.is_empty());
        return Value::Null;
    }
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn reads_project_contracts() {
    let root = Path::new("../..");
    let out = run(root, &["check"], 0);
    assert_eq!(out["result"], "pass");
    assert!(out["features"].as_u64().unwrap() >= 6);
    let graph = run(root, &["relate", "F-MAP-001"], 0);
    assert_eq!(graph["referencedBy"][0]["id"], "F-COMPARE-001");
    assert_eq!(graph["related"][0]["id"], "F-MAP-002");
    run(root, &["test", "F-UNKNOWN-001"], 2);
    run(root, &["test", "--runner", "unknown"], 2);
    run(root, &["test", "--runner", "source", "--runner", "typo"], 2);
}

const FIRST: &str = r#"
[[features]]
id="F-CHECK-001"
title="A sample"
description="Current behavior"
rfc=[1]
[[features.expectations]]
input="Start the operation"
output="It finishes"
case="finishes"
runner="unit"
"#;
fn fixture(contents: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    fs::create_dir_all(p.join("spec/features/nested")).unwrap();
    fs::write(p.join("spec/features/nested/sample.toml"), contents).unwrap();
    fs::write(
        p.join("cycles.toml"),
        "version=1\n[runners.unit]\npackage='sample'\ntest='cases'\n",
    )
    .unwrap();
    dir
}

#[test]
fn checks_all_contracts_before_selecting_ids() {
    for invalid in [
        FIRST.replace("rfc=[1]", "related=['F-NO-001']\nrfc=[1]"),
        FIRST.replace("runner=\"unit\"", "runner=\"off\""),
        FIRST.replace("case=", "mistyped="),
        FIRST.replace("F-CHECK-001", "F-check-1"),
        FIRST.replace("title=", "pending=true\ntitle="),
        format!("{FIRST}{FIRST}"),
        format!("{FIRST}{}", FIRST.replace("001", "002")),
    ] {
        let d = fixture(&invalid);
        let out = run(d.path(), &["hash", "F-NO-999"], 1);
        assert!(!out["problems"].as_array().unwrap().is_empty());
    }
    let d = fixture(FIRST);
    fs::write(d.path().join("cycles.toml"), "version=2").unwrap();
    run(d.path(), &["check"], 2);
}

#[test]
fn validates_the_future_set_and_reports_each_state() {
    let marked = FIRST.replace("title=", "pending=true\ntitle=");
    let d = fixture(&marked);
    let p = d.path();
    let pending = p.join("spec/pending.toml");
    fs::write(&pending, FIRST).unwrap();
    run(p, &["check"], 1);
    fs::write(&pending, FIRST.replace("finishes", "ends")).unwrap();
    assert_eq!(run(p, &["relate", "F-CHECK-001"], 0)["state"], "gap");
    assert_ne!(
        run(p, &["hash"], 0)["features"][0]["hash"],
        run(p, &["hash", "--pending"], 0)["features"][0]["hash"]
    );
    fs::write(&pending, "retire=['F-CHECK-001']").unwrap();
    assert_eq!(run(p, &["relate", "F-CHECK-001"], 0)["state"], "retiring");
    assert_eq!(
        run(p, &["hash", "--pending"], 0)["retire"],
        json!(["F-CHECK-001"])
    );
    fs::write(
        p.join("spec/features/nested/sample.toml"),
        "[[features]]\nid='F-CHECK-001'\npending=true",
    )
    .unwrap();
    run(p, &["check"], 1);
    fs::write(&pending, FIRST).unwrap();
    assert_eq!(run(p, &["test"], 0)["features"][0]["state"], "approved");
    fs::write(&pending, format!("{FIRST}{}", FIRST.replace("001", "002"))).unwrap();
    fs::write(
        p.join("spec/features/other.toml"),
        "[[features]]\nid='F-CHECK-002'\npending=true",
    )
    .unwrap();
    run(p, &["check"], 1);
}

#[test]
fn matches_the_published_c1_vectors() {
    for (description, input, output, late, late_output, digest) in [
        (
            "Order requests that carry the same retry key create one order and one payment.",
            "Send an order request 2 times with the same retry key",
            "1 order, 1 payment. The second response is the same as the first",
            "Send a request with a retry key that is past its retention period",
            "Handled as a new order",
            "391f7f442511f024e9b2307078a4d71f5c5d67ed900fde149f5fc06d45e8013a",
        ),
        (
            "같은 재시도 키로 들어온 주문 요청은 주문과 결제를 한 번씩만 만든다.",
            "같은 재시도 키로 주문 요청을 2번 보낸다",
            "주문 1건, 결제 1건. 두 번째 응답은 첫 번째와 같다",
            "보존 기간이 지난 재시도 키로 요청한다",
            "새 주문으로 처리한다",
            "0a21493608b3e2ddd401ec0a62558fc6e1426f7d3842e4844a2ff913116852f0",
        ),
    ] {
        let text = format!(
            r#"
[[features]]
id="F-ORDER-001"
title="Orders"
description="{description}"
rfc=[14,21]
scope=["payment","order","payment"]
[[features.expectations]]
input="{input}"
output="{output}"
case="test_retry_creates_one_order"
runner="unit"
[[features.expectations]]
input="{late}"
output="{late_output}"
case="test_expired_key_creates_new_order"
runner="unit"
"#
        );
        let d = fixture(&text);
        let hash = |p: &Path| run(p, &["hash"], 0)["features"][0]["hash"].clone();
        assert_eq!(hash(d.path()), format!("c1:sha256:{digest}"));
        assert_eq!(
            hash(d.path()),
            hash(
                fixture(
                    &text
                        .replace("Orders", "Edited")
                        .replace(description, &description.replace(' ', "  "))
                )
                .path()
            )
        );
        assert_ne!(
            hash(d.path()),
            hash(fixture(&text.replace(output, &format!("{output} "))).path())
        );
    }
}

#[test]
fn a_missing_or_ignored_test_cannot_pass_or_satisfy_an_exception() {
    let d = fixture(FIRST);
    let p = d.path();
    fs::create_dir_all(p.join("viewer/tests")).unwrap();
    fs::write(
        p.join("viewer/Cargo.toml"),
        "[package]\nname='sample'\nversion='0.0.0'\nedition='2024'\n[workspace]\n",
    )
    .unwrap();
    let source = p.join("viewer/tests/cases.rs");
    fs::write(&source, "#[test] fn finishes_later() {}").unwrap();
    assert!(
        Command::new("cargo")
            .current_dir(p.join("viewer"))
            .args(["generate-lockfile", "--offline"])
            .status()
            .unwrap()
            .success()
    );
    run(p, &["test"], 2);
    fs::write(&source, "#[test] #[ignore] fn finishes() {}").unwrap();
    run(p, &["test"], 2);
    fs::write(&source, "#[test] #[should_panic] fn finishes() {panic!()}").unwrap();
    run(p, &["test"], 0);
    fs::write(&source, "#[test] fn finishes() {panic!()}").unwrap();
    run(p, &["test", "--each"], 1);
    fs::write(p.join("spec/exceptions.toml"),"[[exceptions]]\nfeature='F-CHECK-001'\ncases=['finishes']\nuntil='2026-01-02'\nissue=1\nwhy='Testing an exception'").unwrap();
    let command = ["test", "--date", "2026-01-02"];
    assert_eq!(
        run(p, &command, 0)["features"][0]["cases"][0]["result"],
        "excepted"
    );
    run(p, &["test", "--date", "2026-01-03"], 1);
    fs::write(&source, "#[test] fn finishes() {}").unwrap();
    run(p, &command, 1);
}

#[test]
fn areas_may_have_several_names_each_starting_with_a_letter() {
    for (id, code) in [
        ("F-ORDER-ITEM-001", 0),
        ("F-A2-ITEM3-1234", 0),
        ("F-1A-001", 1),
        ("F-A-1B-123", 1),
        ("F-A--123", 1),
    ] {
        let dir = fixture(&FIRST.replace("F-CHECK-001", id));
        run(dir.path(), &["check"], code);
    }
}

#[test]
fn reports_empty_review_lists_and_identifies_bad_entries() {
    let out = Command::new(env!("CARGO_BIN_EXE_cycles"))
        .current_dir("../..")
        .args(["relate", "F-MAP-003"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("Fs this F references\n  none")
    );
    let dir = fixture(&format!(
        "{FIRST}{}",
        FIRST.replace("001", "002").replace("title=", "titel=")
    ));
    let err = run(dir.path(), &["check"], 1);
    let issue = err["problems"][0].as_str().unwrap();
    assert!(
        issue.contains("F-CHECK-002") && issue.contains("titel"),
        "{issue}"
    );
}
