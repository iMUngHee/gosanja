use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use gosanja_schema::bundle::{
    self, ArchiveProfile, COMPARISON_NAME, ComparisonArchive, ComparisonDescriptor, ComparisonSide,
    DIFF_NAMES, END_LEN, Entry, STRUCTURE_NAME, STRUCTURE_POLICY_NAME, STRUCTURE_REPORT_NAME,
};
use sha2::{Digest, Sha256};

fn comparison_cli(args: &[&Path]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_gosanja"))
        .env_clear()
        .args(args)
        .output()
        .expect("run gosanja")
}

fn comparison_fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/comparison-bundle/example.gj")
}

fn comparison_status(output: &Output, code: i32, diagnostic: &str) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(code), "{stderr}");
    if code != 0 {
        assert!(
            stderr.contains(diagnostic),
            "expected {diagnostic:?} in {stderr}"
        );
    }
}

fn compare_unpack(input: &Path, out: &Path) -> Output {
    comparison_cli(&[Path::new("unpack"), input, Path::new("--out"), out])
}

fn compare_pack(root: &Path, out: &Path) -> Output {
    comparison_cli(&[
        Path::new("pack"),
        Path::new("--comparison"),
        root,
        Path::new("--out"),
        out,
    ])
}

fn compare_validate(path: &Path) -> Output {
    comparison_cli(&[Path::new("validate"), path])
}

fn comparison_layout(bytes: &[u8]) -> ComparisonArchive {
    let end = bytes.len() - END_LEN as usize;
    let directory = bundle::read_end(bytes.len() as u64, &bytes[end..]).unwrap();
    match directory
        .read_any(&bytes[directory.offset as usize..end])
        .unwrap()
    {
        ArchiveProfile::Comparison(comparison) => comparison,
        ArchiveProfile::Snapshot(_) => panic!("expected comparison layout"),
    }
}

fn comparison_parts(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    comparison_layout(bytes)
        .entries()
        .iter()
        .map(|entry| {
            let start = (entry.offset() + entry.header_size()) as usize;
            (
                entry.name().to_owned(),
                bytes[start..start + entry.size() as usize].to_vec(),
            )
        })
        .collect()
}

fn seal_comparison(parts: BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut output = Vec::new();
    let mut entries = Vec::new();
    for (name, bytes) in parts {
        let entry = Entry::comparison(
            &name,
            output.len().try_into().unwrap(),
            bytes.len().try_into().unwrap(),
            bundle::crc32(&bytes),
        )
        .unwrap();
        output.extend_from_slice(&entry.local_header());
        output.extend_from_slice(&bytes);
        entries.push(entry);
    }
    output.extend(ComparisonArchive::new(entries).unwrap().trailer());
    output
}

fn comparison_diff_id(diff: &BTreeMap<String, Vec<u8>>) -> String {
    use std::fmt::Write as _;
    let mut digest = Sha256::new();
    for name in DIFF_NAMES {
        bundle::feed_graph_member(name, Some(&diff[&format!("diff-{name}")]), |bytes| {
            digest.update(bytes);
        });
    }
    let mut result = String::from("sha256:");
    for byte in digest.finalize() {
        write!(&mut result, "{byte:02x}").unwrap();
    }
    result
}

#[test]
fn comparison_fixture_round_trips_sources_structure_and_nonempty_diff() {
    let fixture = comparison_fixture();
    let bytes = fs::read(&fixture).unwrap();
    let archive = comparison_layout(&bytes);
    assert_eq!(archive.entries().len(), 35);
    let originals = archive
        .entries()
        .iter()
        .filter(|entry| bundle::is_source_name(entry.name()))
        .count();
    assert_eq!(originals, 8, "four old and five new originals, one shared");
    assert!(
        archive
            .snapshot(ComparisonSide::Old, STRUCTURE_NAME)
            .is_none()
    );
    assert!(
        archive
            .snapshot(ComparisonSide::New, STRUCTURE_REPORT_NAME)
            .is_some()
    );

    let temp = tempfile::tempdir().unwrap();
    let unpacked = temp.path().join("unpacked");
    comparison_status(&compare_validate(&fixture), 0, "");
    comparison_status(&compare_unpack(&fixture, &unpacked), 0, "");
    let old = unpacked.join("old");
    let new = unpacked.join("new");
    let new_policy = fixture.with_file_name(STRUCTURE_POLICY_NAME);
    assert_eq!(
        fs::read(new.join(STRUCTURE_POLICY_NAME)).unwrap(),
        fs::read(new_policy).unwrap()
    );
    assert!(!old.join(STRUCTURE_POLICY_NAME).exists());

    let packed = temp.path().join("packed.gj");
    comparison_status(&compare_pack(&unpacked, &packed), 0, "");
    assert_eq!(fs::read(packed).unwrap(), bytes);
    let direct = temp.path().join("direct.gj");
    comparison_status(
        &comparison_cli(&[
            Path::new("diff"),
            &old,
            &new,
            Path::new("--bundle"),
            Path::new("--out"),
            &direct,
        ]),
        0,
        "",
    );
    assert_eq!(fs::read(direct).unwrap(), bytes);

    let old_zip = temp.path().join("old.gj");
    let new_zip = temp.path().join("new.gj");
    for (side, zip) in [(&old, &old_zip), (&new, &new_zip)] {
        comparison_status(
            &comparison_cli(&[Path::new("pack"), side, Path::new("--out"), zip]),
            0,
            "",
        );
    }
    let joined = temp.path().join("joined.gj");
    comparison_status(
        &comparison_cli(&[
            Path::new("diff"),
            &old_zip,
            &new_zip,
            Path::new("--bundle"),
            Path::new("--out"),
            &joined,
        ]),
        0,
        "",
    );
    assert_eq!(fs::read(joined).unwrap(), bytes);
    let self_diff = temp.path().join("self.gj");
    comparison_status(
        &comparison_cli(&[
            Path::new("diff"),
            &new_zip,
            &new_zip,
            Path::new("--bundle"),
            Path::new("--out"),
            &self_diff,
        ]),
        0,
        "",
    );
    let self_parts = comparison_parts(&fs::read(self_diff).unwrap());
    let identities = ComparisonDescriptor::read(&self_parts[COMPARISON_NAME]).unwrap();
    assert_eq!(
        identities.snapshot_id(ComparisonSide::Old),
        identities.snapshot_id(ComparisonSide::New)
    );
    assert_eq!(self_parts["diff-entities.jsonl"].as_slice(), b"");
}

#[test]
fn comparison_rejects_unrelated_diff_even_with_fresh_declared_hashes() {
    let fixture = comparison_fixture();
    let temp = tempfile::tempdir().unwrap();
    let unpacked = temp.path().join("unpacked");
    comparison_status(&compare_unpack(&fixture, &unpacked), 0, "");
    let mut members = comparison_parts(&fs::read(&fixture).unwrap());
    let previous = ComparisonDescriptor::read(&members[COMPARISON_NAME]).unwrap();
    let old_snapshot = unpacked.join("old");
    let unrelated = temp.path().join("unrelated");
    comparison_status(
        &comparison_cli(&[
            Path::new("diff"),
            &old_snapshot,
            &old_snapshot,
            Path::new("--out"),
            &unrelated,
        ]),
        0,
        "",
    );
    for name in DIFF_NAMES {
        let diff = fs::read(unrelated.join(name)).unwrap();
        fs::write(unpacked.join("diff").join(name), &diff).unwrap();
        members.insert(format!("diff-{name}"), diff);
    }
    let packed = temp.path().join("refused.gj");
    comparison_status(&compare_pack(&unpacked, &packed), 3, "diff does not derive");
    assert!(!packed.exists());
    let descriptor = ComparisonDescriptor::new(
        previous.snapshot_id(ComparisonSide::Old).to_owned(),
        previous.snapshot_id(ComparisonSide::New).to_owned(),
        comparison_diff_id(&members),
    )
    .unwrap();
    members.insert(COMPARISON_NAME.to_owned(), descriptor.bytes());
    let forged = temp.path().join("mismatch.gj");
    fs::write(&forged, seal_comparison(members)).unwrap();
    comparison_status(&compare_validate(&forged), 1, "diff does not derive");
    let out = temp.path().join("must-not-exist");
    comparison_status(&compare_unpack(&forged, &out), 3, "diff does not derive");
    assert!(!out.exists());
}

#[test]
fn both_input_copies_of_shared_originals_are_verified() {
    let fixture = comparison_fixture();
    let temp = tempfile::tempdir().unwrap();
    let unpacked = temp.path().join("unpacked");
    comparison_status(&compare_unpack(&fixture, &unpacked), 0, "");
    let shared = fs::read_dir(unpacked.join("old"))
        .unwrap()
        .find_map(|entry| {
            let name = entry.unwrap().file_name().into_string().unwrap();
            (bundle::is_source_name(&name) && unpacked.join("new").join(&name).is_file())
                .then_some(name)
        })
        .unwrap();
    let out = temp.path().join("out.gj");
    for side in ["old", "new"] {
        let path = unpacked.join(side).join(&shared);
        let mut bytes = fs::read(&path).unwrap();
        bytes[0] ^= 1;
        fs::write(&path, &bytes).unwrap();
        comparison_status(&compare_pack(&unpacked, &out), 3, "SHA-256 mismatch");
        assert!(!out.exists());
        bytes[0] ^= 1;
        fs::write(path, bytes).unwrap();
    }
    let canonical = fs::read(fixture).unwrap();
    let mut without_crc = canonical.clone();
    let archive = comparison_layout(&canonical);
    let member = archive.original(&shared).unwrap();
    without_crc[(member.offset() + member.header_size()) as usize] ^= 1;
    fs::write(&out, without_crc).unwrap();
    comparison_status(&compare_validate(&out), 1, "CRC mismatch");

    let mut members = comparison_parts(&canonical);
    members.get_mut(&shared).unwrap()[0] ^= 1;
    fs::write(&out, seal_comparison(members)).unwrap();
    comparison_status(&compare_validate(&out), 1, "SHA-256 mismatch");
    let destination = temp.path().join("not-restored");
    comparison_status(&compare_unpack(&out, &destination), 3, "SHA-256 mismatch");
    assert!(!destination.exists());
}

#[test]
fn comparison_bounds_output_and_rejects_snapshot_only_operations() {
    let fixture = comparison_fixture();
    let temp = tempfile::tempdir().unwrap();
    let occupied = temp.path().join("occupied");
    fs::create_dir(&occupied).unwrap();
    for marker in [
        "gosanja-snapshot",
        "gosanja-diff",
        "gosanja-comparison-bundle",
    ] {
        let manifest = format!("{{\"format\":\"{marker}\"}}");
        let sentinel = occupied.join("manifest.json");
        fs::write(&sentinel, &manifest).unwrap();
        comparison_status(&compare_unpack(&fixture, &occupied), 2, "empty directory");
        assert_eq!(fs::read_to_string(sentinel).unwrap(), manifest);
    }
    let unpacked = temp.path().join("old-install");
    comparison_status(&compare_unpack(&fixture, &unpacked), 0, "");
    comparison_status(&compare_unpack(&fixture, &unpacked), 2, "empty directory");
    let out = temp.path().join("protected.gj");
    fs::write(&out, b"existing").unwrap();
    comparison_status(
        &comparison_cli(&[
            Path::new("diff"),
            &occupied,
            &occupied,
            Path::new("--bundle"),
            Path::new("--out"),
            &out,
        ]),
        2,
        "already exists",
    );
    assert_eq!(fs::read(&out).unwrap(), b"existing");
    let old = unpacked.join("old");
    let new = unpacked.join("new");
    comparison_status(
        &comparison_cli(&[
            Path::new("diff"),
            &old,
            &new,
            Path::new("--bundle"),
            Path::new("--out"),
            &old.join("nested.gj"),
        ]),
        2,
        "overlaps",
    );
    let unused = temp.path().join("unused");
    let config = fixture.with_file_name(STRUCTURE_POLICY_NAME);
    for arguments in [
        vec![
            Path::new("diff"),
            &fixture,
            &new,
            Path::new("--out"),
            &unused,
        ],
        vec![
            Path::new("pack"),
            &fixture,
            Path::new("--without-structure-report"),
            Path::new("--out"),
            &unused,
        ],
        vec![
            Path::new("structure"),
            Path::new("check"),
            &fixture,
            Path::new("--config"),
            &config,
        ],
        vec![Path::new("validate"), &fixture, Path::new("--root"), &old],
    ] {
        comparison_status(&comparison_cli(&arguments), 2, "single snapshot");
    }
    assert!(!unused.exists());
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 3);
}

#[test]
fn comparison_checks_revisions_and_allows_a_different_gosanja_producer_stamp() {
    let original = comparison_parts(&fs::read(comparison_fixture()).unwrap());
    let temp = tempfile::tempdir().unwrap();
    let candidate = temp.path().join("candidate.gj");
    let destination = temp.path().join("unpacked");
    let mut unsupported = original.clone();
    let descriptor = std::str::from_utf8(&original[COMPARISON_NAME]).unwrap();
    unsupported.insert(
        COMPARISON_NAME.to_owned(),
        descriptor.replacen("\"1.0\"", "\"2.0\"", 1).into_bytes(),
    );
    fs::write(&candidate, seal_comparison(unsupported)).unwrap();
    comparison_status(&compare_validate(&candidate), 2, "unsupported comparison");
    comparison_status(
        &compare_unpack(&candidate, &destination),
        2,
        "unsupported comparison",
    );
    assert!(!destination.exists());

    let mut stamped = original;
    let previous = ComparisonDescriptor::read(&stamped[COMPARISON_NAME]).unwrap();
    let manifest: serde_json::Value =
        serde_json::from_slice(&stamped["diff-manifest.json"]).unwrap();
    let version = manifest["tool"]["version"].as_str().unwrap();
    let manifest = std::str::from_utf8(&stamped["diff-manifest.json"]).unwrap();
    let stamped_manifest = manifest.replace(
        &format!("\"version\":\"{version}\""),
        "\"version\":\"0.0.0\"",
    );
    assert_ne!(manifest, stamped_manifest);
    stamped.insert("diff-manifest.json".into(), stamped_manifest.into_bytes());
    let descriptor = ComparisonDescriptor::new(
        previous.snapshot_id(ComparisonSide::Old).to_owned(),
        previous.snapshot_id(ComparisonSide::New).to_owned(),
        comparison_diff_id(&stamped),
    )
    .unwrap();
    stamped.insert(COMPARISON_NAME.to_owned(), descriptor.bytes());
    let bytes = seal_comparison(stamped);
    fs::write(&candidate, &bytes).unwrap();
    fs::create_dir(&destination).unwrap();
    comparison_status(&compare_validate(&candidate), 0, "");
    comparison_status(&compare_unpack(&candidate, &destination), 0, "");
    let repacked = temp.path().join("repacked.gj");
    comparison_status(&compare_pack(&destination, &repacked), 0, "");
    assert_eq!(fs::read(repacked).unwrap(), bytes);
}

#[test]
fn comparison_originals_belong_only_to_the_side_that_declares_them() {
    let fixture = comparison_fixture();
    let temp = tempfile::tempdir().unwrap();
    let unpacked = temp.path().join("unpacked");
    comparison_status(&compare_unpack(&fixture, &unpacked), 0, "");
    let old = unpacked.join("old");
    let new = unpacked.join("new");
    let source_name = comparison_layout(&fs::read(&fixture).unwrap())
        .entries()
        .iter()
        .map(Entry::name)
        .find(|name| {
            bundle::is_source_name(name) && old.join(name).is_file() && new.join(name).is_file()
        })
        .unwrap()
        .to_owned();

    let stripped = temp.path().join("stripped.gj");
    comparison_status(
        &comparison_cli(&[
            Path::new("pack"),
            &old,
            Path::new("--without-sources"),
            Path::new("--out"),
            &stripped,
        ]),
        0,
        "",
    );
    let bundle = temp.path().join("mixed.gj");
    comparison_status(
        &comparison_cli(&[
            Path::new("diff"),
            &stripped,
            &new,
            Path::new("--bundle"),
            Path::new("--out"),
            &bundle,
        ]),
        0,
        "",
    );
    let mut opened = gosanja_core::bundle::open_comparison(&bundle).unwrap();
    assert!(opened.sources_descriptor(ComparisonSide::Old).is_none());
    assert_eq!(
        opened.original(ComparisonSide::Old, &source_name).unwrap(),
        None
    );
    let original = fs::read(new.join(&source_name)).unwrap();
    assert_eq!(
        opened
            .original(ComparisonSide::New, &source_name)
            .unwrap()
            .as_deref(),
        Some(original.as_slice())
    );
    let restored = temp.path().join("mixed");
    comparison_status(&compare_unpack(&bundle, &restored), 0, "");
    assert!(!restored.join("old").join(&source_name).exists());
    assert_eq!(
        fs::read(restored.join("new").join(&source_name)).unwrap(),
        original
    );
}
