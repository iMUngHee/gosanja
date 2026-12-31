use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use gosanja_schema::bundle::{
    self, MAX_STRUCTURE_POLICY, STRUCTURE_NAME, STRUCTURE_POLICY_NAME, STRUCTURE_REPORT_NAME,
};
use serde_json::Value;

use super::{contents, ok, run_bundle_cli};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

fn assert_error(result: &Output, code: i32, diagnostic: &str) {
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert_eq!(result.status.code(), Some(code), "{stderr}");
    assert!(
        stderr.contains(diagnostic),
        "{diagnostic:?} missing from {stderr}"
    );
}

fn unpack(input: &Path, output: &Path) {
    ok(&run_bundle_cli([
        Path::new("unpack"),
        input,
        Path::new("--out"),
        output,
    ]));
}

fn pack(input: &Path, output: &Path, flags: &[&Path]) -> Output {
    run_bundle_cli(
        [Path::new("pack"), input, Path::new("--out"), output]
            .into_iter()
            .chain(flags.iter().copied()),
    )
}

fn index(root: &Path, scip: &Path, out: &Path, flags: &[&str]) -> Output {
    run_bundle_cli(
        [
            Path::new("index"),
            Path::new("--root"),
            root,
            Path::new("--scip"),
            scip,
            Path::new("--out"),
            out,
        ]
        .into_iter()
        .chain(flags.iter().map(Path::new)),
    )
}

fn prepare_project(temp: &Path) -> PathBuf {
    let root = temp.join("snapshot-bundle");
    let input = fixture("snapshot-bundle");
    fs::create_dir_all(root.join("src")).unwrap();
    for file in fs::read_dir(input.join("src")).unwrap() {
        let file = file.unwrap();
        fs::copy(file.path(), root.join("src").join(file.file_name())).unwrap();
    }
    fs::copy(
        fixture("snapshot-structure-report").join(STRUCTURE_POLICY_NAME),
        root.join(STRUCTURE_POLICY_NAME),
    )
    .unwrap();
    root
}

#[test]
fn index_pack_and_check_agree_with_a_real_policy_bearing_fixture() {
    let temp = tempfile::tempdir().unwrap();
    let root = prepare_project(temp.path());
    let scip = fixture("snapshot-bundle/index.scip");
    let direct = temp.path().join("direct.gj");
    let directory = temp.path().join("snapshot");
    let unpacked = temp.path().join("unpacked");
    let repacked = temp.path().join("repacked.gj");
    ok(&index(&root, &scip, &directory, &[]));
    ok(&index(&root, &scip, &direct, &["--bundle"]));
    ok(&run_bundle_cli([Path::new("validate"), &direct]));
    ok(&run_bundle_cli([Path::new("validate"), &directory]));
    unpack(&direct, &unpacked);
    assert_eq!(contents(&directory), contents(&unpacked));
    ok(&pack(&unpacked, &repacked, &[]));
    let expected = fixture("snapshot-structure-report");
    for archive in [&direct, &repacked] {
        assert_eq!(
            fs::read(archive).unwrap(),
            fs::read(expected.join("example.gj")).unwrap()
        );
    }

    let policy = root.join(STRUCTURE_POLICY_NAME);
    let attached = fs::read(directory.join(STRUCTURE_REPORT_NAME)).unwrap();
    assert_eq!(
        fs::read(directory.join(STRUCTURE_POLICY_NAME)).unwrap(),
        fs::read(&policy).unwrap()
    );
    assert_eq!(
        attached,
        fs::read(expected.join("expected/example-report.json")).unwrap()
    );
    for input in [&directory, &direct] {
        let report = run_bundle_cli([
            Path::new("structure"),
            Path::new("check"),
            input,
            Path::new("--config"),
            &policy,
            Path::new("--format"),
            Path::new("json"),
        ]);
        ok(&report);
        assert_eq!(report.stdout, attached);
    }
}

#[test]
fn stored_reports_are_what_a_check_prints() {
    let temp = tempfile::tempdir().unwrap();
    let compared = temp.path().join("compared");
    unpack(&fixture("comparison-bundle/example.gj"), &compared);
    let scopes = fixture("multi-language");
    for (snapshot, policy, report) in [
        (
            compared.join("new"),
            compared.join("new").join(STRUCTURE_POLICY_NAME),
            compared.join("new").join(STRUCTURE_REPORT_NAME),
        ),
        (
            scopes.join("expected-partial"),
            scopes.join(STRUCTURE_POLICY_NAME),
            scopes
                .join("expected-transport")
                .join(STRUCTURE_REPORT_NAME),
        ),
    ] {
        let check = run_bundle_cli([
            Path::new("structure"),
            Path::new("check"),
            &snapshot,
            Path::new("--config"),
            &policy,
            Path::new("--format"),
            Path::new("json"),
        ]);
        let stored = fs::read_to_string(&report).unwrap();
        assert_eq!(String::from_utf8_lossy(&check.stdout), stored);
    }
}

const NO_CYCLES: &str = r#"
format-version = 1
[scope]
include = ["."]
[[rule]]
name = "files"
kind = "no-cycles"
group-by = "file"
"#;

fn check_attached(input: &Path) -> Vec<u8> {
    let report = run_bundle_cli([
        Path::new("structure"),
        Path::new("check"),
        input,
        Path::new("--snapshot-config"),
        Path::new("--format"),
        Path::new("json"),
    ]);
    ok(&report);
    report.stdout
}

#[test]
fn a_rule_that_refuses_cycles_travels_with_a_report_of_its_own_revision() {
    let temp = tempfile::tempdir().unwrap();
    let root = prepare_project(temp.path());
    fs::write(root.join(STRUCTURE_POLICY_NAME), NO_CYCLES).unwrap();
    let scip = fixture("snapshot-bundle/index.scip");
    let directory = temp.path().join("snapshot");
    let bundle = temp.path().join("snapshot.gj");
    ok(&index(&root, &scip, &directory, &[]));
    ok(&index(&root, &scip, &bundle, &["--bundle"]));
    let composite = temp.path().join("composite.gj");
    let policy = root.join(STRUCTURE_POLICY_NAME);
    ok(&pack(
        &fixture("multi-language/expected"),
        &composite,
        &[Path::new("--config"), &policy],
    ));
    let unpacked = temp.path().join("unpacked");
    unpack(&composite, &unpacked);
    for (input, files, schema) in [
        (&directory, &directory, "0.11"),
        (&bundle, &directory, "0.11"),
        (&composite, &unpacked, "0.12"),
    ] {
        ok(&run_bundle_cli([Path::new("validate"), input]));
        let attached = fs::read(files.join(STRUCTURE_REPORT_NAME)).unwrap();
        assert_eq!(check_attached(input), attached);
        let report: Value = serde_json::from_slice(&attached).unwrap();
        assert_eq!(report["format-version"], 4);
        assert_eq!(report["schema"], "0.4");
        assert_eq!(report["inputs"]["current"]["schema"], schema);
        assert_eq!(
            fs::read(files.join(STRUCTURE_NAME)).unwrap(),
            bundle::NO_CYCLES_STRUCTURE_DESCRIPTOR
        );
    }

    let refused = |file: &str, replacement: &[u8], error: &str| {
        let path = directory.join(file);
        let original = fs::read(&path).unwrap();
        fs::write(&path, replacement).unwrap();
        let result = run_bundle_cli([Path::new("validate"), &directory]);
        assert_error(&result, 1, error);
        fs::write(path, original).unwrap();
    };
    refused(
        STRUCTURE_NAME,
        bundle::STRUCTURE_DESCRIPTOR,
        "structure descriptor does not match the report's format-version",
    );
    let mut report: Value =
        serde_json::from_slice(&fs::read(directory.join(STRUCTURE_REPORT_NAME)).unwrap()).unwrap();
    report["format-version"] = 2.into();
    report.as_object_mut().unwrap().remove("schema");
    fs::write(directory.join(STRUCTURE_NAME), bundle::STRUCTURE_DESCRIPTOR).unwrap();
    refused(
        STRUCTURE_REPORT_NAME,
        format!("{report}\n").as_bytes(),
        "does not match the structure report schema",
    );
}

#[test]
fn attachment_consumers_verify_graph_policy_descriptor_and_one_input() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = fixture("snapshot-structure-report/example.gj");
    let directory = temp.path().join("unpacked");
    unpack(&bundle, &directory);
    let output = temp.path().join("protected.gj");
    let check = |file: &str, replacement: Vec<u8>, error: &str| {
        let path = directory.join(file);
        let original = fs::read(&path).unwrap();
        fs::write(&path, replacement).unwrap();
        assert_error(
            &run_bundle_cli([Path::new("validate"), &directory]),
            1,
            error,
        );
        assert_error(&pack(&directory, &output, &[]), 3, error);
        assert!(!output.exists());
        fs::write(path, original).unwrap();
    };

    let mut policy = fs::read(directory.join(STRUCTURE_POLICY_NAME)).unwrap();
    policy.extend_from_slice(b"# changed bytes\r\n");
    check(STRUCTURE_POLICY_NAME, policy, "policy-id does not match");
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(directory.join("manifest.json")).unwrap()).unwrap();
    manifest["project"]["name"] = Value::String("a different project".into());
    check(
        "manifest.json",
        format!("{manifest}\n").into_bytes(),
        "snapshot-id does not match",
    );
    let mut descriptor = bundle::STRUCTURE_DESCRIPTOR.to_vec();
    descriptor.insert(descriptor.len() - 1, b' ');
    check(STRUCTURE_NAME, descriptor, "noncanonical structure.json");
    let report: Value =
        serde_json::from_slice(&fs::read(directory.join(STRUCTURE_REPORT_NAME)).unwrap()).unwrap();
    for previous in [Value::Null, report["inputs"]["current"].clone()] {
        let mut report = report.clone();
        report["inputs"]["previous"] = previous;
        check(
            STRUCTURE_REPORT_NAME,
            format!("{report}\n").into_bytes(),
            "must not contain inputs.previous",
        );
    }
}

#[test]
fn graph_only_commands_skip_corrupted_structure_payloads() {
    let temp = tempfile::tempdir().unwrap();
    let original = fixture("snapshot-structure-report/example.gj");
    let mut bytes = fs::read(&original).unwrap();
    let end = bytes.len() - bundle::END_LEN as usize;
    let directory = bundle::read_end(bytes.len() as u64, &bytes[end..]).unwrap();
    let archive = directory
        .read(&bytes[directory.offset as usize..end])
        .unwrap();
    let report = archive.get(STRUCTURE_REPORT_NAME).unwrap();
    bytes[(report.offset() + report.header_size()) as usize] ^= 1;
    let damaged = temp.path().join("damaged.gj");
    fs::write(&damaged, bytes).unwrap();
    assert_error(
        &run_bundle_cli([Path::new("validate"), &damaged]),
        1,
        "CRC mismatch",
    );
    assert_error(
        &run_bundle_cli([
            Path::new("unpack"),
            &damaged,
            Path::new("--out"),
            &temp.path().join("unpack"),
        ]),
        3,
        "CRC mismatch",
    );
    ok(&run_bundle_cli([
        Path::new("diff"),
        &original,
        &damaged,
        Path::new("--out"),
        &temp.path().join("comparison"),
    ]));
    let config = fixture("snapshot-structure-report/gosanja.toml");
    let check = run_bundle_cli([
        Path::new("structure"),
        Path::new("check"),
        &damaged,
        Path::new("--config"),
        &config,
        Path::new("--format"),
        Path::new("json"),
    ]);
    ok(&check);
    assert_eq!(
        check.stdout,
        fs::read(fixture(
            "snapshot-structure-report/expected/example-report.json"
        ))
        .unwrap()
    );
}

#[test]
fn pack_discovers_only_its_input_policy_and_can_strip_a_partial_attachment() {
    let temp = tempfile::tempdir().unwrap();
    let original = fixture("snapshot-bundle/example.gj");
    let config = fixture("snapshot-structure-report/gosanja.toml");
    let directory = temp.path().join("input");
    let output = temp.path().join("output.gj");
    unpack(&original, &directory);
    let unchanged = contents(&directory);
    ok(&pack(
        &directory,
        &output,
        &[Path::new("--config"), &config],
    ));
    assert_eq!(contents(&directory), unchanged);
    let attached = fs::read(&output).unwrap();
    let output = temp.path().join("bare.gj");
    fs::copy(&config, directory.join(STRUCTURE_POLICY_NAME)).unwrap();
    ok(&run_bundle_cli([Path::new("validate"), &directory]));
    ok(&pack(&directory, &output, &[]));
    assert_eq!(fs::read(&output).unwrap(), attached);
    let output = temp.path().join("partial.gj");
    assert_error(
        &pack(&directory, &output, &[Path::new("--config"), &config]),
        2,
        "reserved structure members",
    );
    fs::write(directory.join(STRUCTURE_REPORT_NAME), b"unreadable report").unwrap();
    assert_error(
        &pack(&directory, &output, &[]),
        3,
        "structure attachment requires",
    );
    assert_error(
        &run_bundle_cli([Path::new("validate"), &directory]),
        1,
        "structure attachment requires",
    );
    ok(&pack(
        &directory,
        &output,
        &[Path::new("--without-structure-report")],
    ));
    assert_eq!(fs::read(&output).unwrap(), fs::read(&original).unwrap());
    assert_error(
        &pack(
            &directory,
            &output,
            &[
                Path::new("--config"),
                &config,
                Path::new("--without-structure-report"),
            ],
        ),
        2,
        "cannot be combined",
    );
}

#[test]
fn scip_index_reports_policy_errors_first_and_keeps_held_or_violating_reports() {
    let temp = tempfile::tempdir().unwrap();
    let root = prepare_project(temp.path());
    let policy = root.join(STRUCTURE_POLICY_NAME);
    let original_policy = fs::read_to_string(&policy).unwrap();
    let scip = fixture("snapshot-bundle/index.scip");
    let missing = temp.path().join("absent.scip");
    let overlap = root.join("overlap");
    let output = temp.path().join("protected.gj");
    ok(&index(&root, &scip, &output, &["--bundle"]));
    let original = fs::read(&output).unwrap();
    fs::write(&policy, b"format-version = 99").unwrap();
    assert_error(&index(&root, &missing, &overlap, &[]), 2, "gosanja.toml");
    assert_error(
        &index(&root, &missing, &overlap, &["--without-structure-report"]),
        3,
        "cannot open",
    );
    assert_error(
        &index(&root, &scip, &output, &["--bundle"]),
        2,
        "gosanja.toml",
    );
    assert_eq!(fs::read(&output).unwrap(), original);
    fs::write(&policy, vec![b'x'; MAX_STRUCTURE_POLICY as usize + 1]).unwrap();
    assert_error(
        &index(&root, &scip, &output, &["--bundle"]),
        3,
        "--without-structure-report",
    );
    assert_eq!(fs::read(&output).unwrap(), original);
    fs::remove_file(&policy).unwrap();
    assert_error(&index(&root, &missing, &overlap, &[]), 3, "cannot open");

    let directory = temp.path().join("status");
    let violating = original_policy.replace("{ from = \"entry\", to = \"views\" }, ", "");
    fs::write(&policy, violating).unwrap();
    ok(&index(&root, &scip, &directory, &[]));
    let report = || -> Value {
        serde_json::from_slice(&fs::read(directory.join(STRUCTURE_REPORT_NAME)).unwrap()).unwrap()
    };
    assert_eq!(report()["status"], "violation");
    let cycles = original_policy
        .replace("allowed-dependencies", "no-cycle-regression")
        .lines()
        .filter(|line| !line.starts_with("allowed = "))
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(
        &policy,
        format!("{cycles}\nnon-increasing = [\"nodes-in-cycles\"]\n"),
    )
    .unwrap();
    ok(&index(&root, &scip, &directory, &["--without-sources"]));
    let held = report();
    assert_eq!(held["status"], "indeterminate");
    assert_eq!(
        held["rules"][0]["comparison"]["reason"],
        "previous snapshot required"
    );
}
