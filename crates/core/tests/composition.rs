use std::fs;
use std::path::{Path, PathBuf};

use gosanja_core::bundle;
use gosanja_core::diff;
use gosanja_core::validate;
use gosanja_core::write::{FsSource, SnapshotFiles, serialise_diff};
use gosanja_schema::snapshot::{GapKind, Rel, split_scoped_key};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/multi-language")
}

#[test]
fn compiler_facts_are_kept_with_their_file_and_producer() {
    let root = fixture();
    let source = FsSource::new(&root).unwrap();
    let files = SnapshotFiles::read(&root.join("expected"));
    let actual = validate::read_checked(&files, Some(&source)).unwrap();
    assert!(actual.diagnostics.is_empty(), "{:?}", actual.diagnostics);
    for (path, name, owner) in [
        ("src/views.rs", "render", "rust@."),
        ("nested/main.go", "main", "go@nested"),
        ("nested/src/index.ts", "run", "typescript@nested"),
    ] {
        let (_, file) = actual
            .files
            .iter()
            .find(|(_, row)| row.path == path)
            .unwrap();
        assert_eq!(file.scope.as_deref(), Some(owner));
        let (_, definition) = actual
            .entities
            .iter()
            .find(|(_, row)| {
                row.name == name && row.def.as_ref().is_some_and(|def| def.file == path)
            })
            .unwrap();
        assert_eq!(split_scoped_key(&definition.key).unwrap().0, owner);
        assert!(
            actual.relations.iter().any(|(_, row)| {
                row.from == definition.key
                    && row.rel == Rel::Ref
                    && row.sites.iter().flatten().any(|site| site.file() == path)
            }),
            "{path}::{name} has no compiler reference"
        );
    }
}

#[test]
fn snapshots_and_bundles_of_the_previous_versions_are_read() {
    let fixtures = fixture().join("..");
    for (name, current, previous) in [
        ("snapshot-bundle/expected", "0.11", "0.9"),
        ("multi-language/expected", "0.12", "0.10"),
    ] {
        let scratch = tempfile::tempdir().unwrap();
        let directory = scratch.path().join("snapshot");
        fs::create_dir(&directory).unwrap();
        for entry in fs::read_dir(fixtures.join(name)).unwrap() {
            let entry = entry.unwrap();
            fs::copy(entry.path(), directory.join(entry.file_name())).unwrap();
        }
        let manifest = directory.join("manifest.json");
        let text = fs::read_to_string(&manifest).unwrap();
        let old = text.replacen(
            &format!(r#""schema":"{current}""#),
            &format!(r#""schema":"{previous}""#),
            1,
        );
        assert_ne!(old, text);
        fs::write(&manifest, &old).unwrap();

        let mut archive = tempfile::NamedTempFile::new_in(scratch.path()).unwrap();
        bundle::write_archive(&directory, archive.as_file_mut(), true).unwrap();
        let output = scratch.path().join("unpacked");
        bundle::unpack(archive.path(), &output).unwrap();
        assert_eq!(
            fs::read_to_string(output.join("manifest.json")).unwrap(),
            old
        );
        let read = validate::read_checked(&SnapshotFiles::read(&output), None).unwrap();
        assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
    }
}

#[test]
fn a_failed_co_root_producer_does_not_manufacture_removals() {
    let root = fixture();
    let old = root.join("expected");
    let partial = root.join("expected-partial");
    let product = diff::compare(&old, &partial).unwrap();
    for (name, actual) in serialise_diff(&product) {
        assert_eq!(
            actual,
            fs::read(root.join("expected-diff").join(name)).unwrap(),
            "{name}"
        );
    }
    let source = FsSource::new(&root).unwrap();
    let failed = validate::read_checked(&SnapshotFiles::read(&partial), Some(&source)).unwrap();
    assert!(failed.diagnostics.is_empty(), "{:?}", failed.diagnostics);
    assert!(failed.gaps.iter().any(|(_, gap)| {
        gap.gap == GapKind::ScopeUnavailable
            && gap.scope.as_deref() == Some("typescript@nested")
            && gap.code.as_deref() == Some("adapter-index-failed")
    }));
    let scratch = tempfile::tempdir().unwrap();
    let mut archive = tempfile::NamedTempFile::new_in(scratch.path()).unwrap();
    bundle::write_archive(&old, archive.as_file_mut(), true).unwrap();
    let output = scratch.path().join("unpacked");
    bundle::unpack(archive.path(), &output).unwrap();
    assert_eq!(
        SnapshotFiles::read(&output).named(),
        SnapshotFiles::read(&old).named()
    );
}
