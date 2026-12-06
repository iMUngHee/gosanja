use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use gosanja_schema::bundle::{self, GRAPH_NAMES, SOURCES_NAME};

fn run_bundle_cli<I, S>(args: I) -> Output
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    Command::new(env!("CARGO_BIN_EXE_gosanja"))
        .args(args)
        .env_clear()
        .output()
        .unwrap()
}

fn ok(result: &Output) {
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

fn contents(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (
                entry.file_name().into_string().unwrap(),
                fs::read(entry.path()).unwrap(),
            )
        })
        .collect()
}

#[test]
fn default_index_and_packed_snapshot_reproduce_the_fixture_bytes() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/snapshot-bundle");
    let index = fixture.join("index.scip");
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().join("indexed");
    let unpacked = temp.path().join("unpacked");
    let thin = temp.path().join("thin");
    let packed = temp.path().join("packed.gj");
    let direct = temp.path().join("direct.gj");
    let thin_zip = temp.path().join("thin.gj");
    let thin_unpacked = temp.path().join("thin-unpacked");

    let export = |output: &Path, flags: &[&str]| {
        ok(&run_bundle_cli(
            [
                Path::new("index"),
                Path::new("--scip"),
                &index,
                Path::new("--root"),
                &fixture,
                Path::new("--out"),
                output,
            ]
            .into_iter()
            .chain(flags.iter().map(Path::new)),
        ));
    };
    export(&directory, &[]);
    export(&direct, &["--bundle"]);
    export(&thin, &["--without-sources"]);
    ok(&run_bundle_cli([
        Path::new("pack"),
        &directory,
        Path::new("--out"),
        &packed,
    ]));
    ok(&run_bundle_cli([
        Path::new("unpack"),
        &packed,
        Path::new("--out"),
        &unpacked,
    ]));
    ok(&run_bundle_cli([Path::new("validate"), &packed]));
    ok(&run_bundle_cli([Path::new("validate"), &unpacked]));
    ok(&run_bundle_cli([
        Path::new("pack"),
        &directory,
        Path::new("--out"),
        &thin_zip,
        Path::new("--without-sources"),
    ]));
    ok(&run_bundle_cli([
        Path::new("unpack"),
        &thin_zip,
        Path::new("--out"),
        &thin_unpacked,
    ]));
    ok(&run_bundle_cli([
        Path::new("diff"),
        &thin,
        &packed,
        Path::new("--out"),
        &temp.path().join("diff"),
    ]));

    let repacked = temp.path().join("repacked.gj");
    ok(&run_bundle_cli([
        Path::new("pack"),
        &unpacked,
        Path::new("--out"),
        &repacked,
    ]));
    assert_eq!(fs::read(&packed).unwrap(), fs::read(repacked).unwrap());

    let expected = contents(&fixture.join("expected"));
    assert_eq!(contents(&directory), expected);
    assert_eq!(contents(&unpacked), expected);
    assert_eq!(fs::read(&packed).unwrap(), fs::read(&direct).unwrap());
    assert_eq!(
        fs::read(packed).unwrap(),
        fs::read(fixture.join("example.gj")).unwrap()
    );
    let graph = contents(&thin);
    assert_eq!(graph.len(), GRAPH_NAMES.len());
    for name in GRAPH_NAMES {
        assert_eq!(graph[name], expected[name]);
    }
    assert_eq!(contents(&thin_unpacked), graph);
    assert_eq!(expected[SOURCES_NAME], bundle::SOURCES_DESCRIPTOR);
    let outlined = std::str::from_utf8(&graph["entities.jsonl"]).unwrap();
    assert!(outlined.contains("\"name\":\"render\""), "{outlined}");
}

#[test]
fn structure_identity_uses_the_same_graph_bytes_in_each_form() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/snapshot-bundle");
    let directory = fixture.join("expected");
    let packed = fixture.join("example.gj");
    let temp = tempfile::tempdir().unwrap();
    let thin = temp.path().join("thin.gj");
    ok(&run_bundle_cli([
        Path::new("pack"),
        &directory,
        Path::new("--out"),
        &thin,
        Path::new("--without-sources"),
    ]));
    let policy = temp.path().join("gosanja.toml");
    fs::write(
        &policy,
        r#"
format-version = 1
[scope]
include = ["src/"]
[[module]]
name = "fixture"
paths = ["src/"]
[[rule]]
name = "directions"
kind = "allowed-dependencies"
group-by = "module"
allowed = []
"#,
    )
    .unwrap();
    let identity = |input: &Path| {
        let report = run_bundle_cli([
            Path::new("structure"),
            Path::new("explain"),
            input,
            Path::new("src/views.rs"),
            Path::new("--config"),
            &policy,
            Path::new("--format"),
            Path::new("json"),
        ]);
        ok(&report);
        let value: serde_json::Value = serde_json::from_slice(&report.stdout).unwrap();
        value["inputs"]["current"]["snapshot-id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(identity(&thin), identity(&directory));
    assert_eq!(identity(&thin), identity(&packed));
}

#[test]
fn round_trip_preserves_crc_and_sha_checks_separately() {
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/snapshot-bundle/example.gj");
    let original = fs::read(&fixture).unwrap();
    let length = original.len() as u64;
    let end = original.len() - bundle::END_LEN as usize;
    let directory = bundle::read_end(length, &original[end..]).unwrap();
    let archive = directory
        .read(&original[directory.offset as usize..end])
        .unwrap();
    let member = archive
        .entries()
        .iter()
        .find(|entry| bundle::is_source_name(entry.name()) && entry.size() > 0)
        .unwrap();
    let offset = member.offset() as usize + member.header_size() as usize;
    let temp = tempfile::tempdir().unwrap();
    let damaged = temp.path().join("damaged.gj");
    let unpacked = temp.path().join("unpacked");

    let mut bytes = original;
    bytes[offset] ^= 1;
    fs::write(&damaged, &bytes).unwrap();
    let crc_error = run_bundle_cli([Path::new("validate"), &damaged]);
    assert!(String::from_utf8_lossy(&crc_error.stderr).contains("CRC mismatch"));

    let crc = bundle::crc32(&bytes[offset..offset + member.size() as usize]);
    let entries = archive
        .entries()
        .iter()
        .map(|entry| {
            let payload = entry.offset() as usize + entry.header_size() as usize;
            let digest = if entry.name() == member.name() {
                crc
            } else {
                bundle::crc32(&bytes[payload..payload + entry.size() as usize])
            };
            bundle::Entry::new(entry.name(), entry.offset(), entry.size(), digest).unwrap()
        })
        .collect();
    let revised = bundle::Archive::new(entries).unwrap();
    let header = revised.get(member.name()).unwrap().local_header();
    bytes[member.offset() as usize..offset].copy_from_slice(&header);
    bytes[directory.offset as usize..].copy_from_slice(&revised.trailer());
    fs::write(&damaged, bytes).unwrap();

    let check = run_bundle_cli([Path::new("validate"), &damaged]);
    assert_eq!(check.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&check.stderr).contains("SHA-256 mismatch"));
    let unpack = run_bundle_cli([Path::new("unpack"), &damaged, Path::new("--out"), &unpacked]);
    assert!(!unpack.status.success());
    assert!(String::from_utf8_lossy(&unpack.stderr).contains("SHA-256 mismatch"));
    assert!(!unpacked.exists());
}

#[path = "bundle_cli/structure.rs"]
mod structure_bundle_tests;
