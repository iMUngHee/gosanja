use gosanja_core::validate::{self, Diagnostic};
use gosanja_core::write::{FsSource, SnapshotFiles};

use crate::support::{fixture, read_dir};

pub(super) fn golden() -> SnapshotFiles {
    read_dir(&fixture("rust-basic").join("expected"))
}

fn slot<'a>(files: &'a mut SnapshotFiles, name: &str) -> &'a mut Option<Vec<u8>> {
    match name {
        "manifest.json" => &mut files.manifest,
        "files.jsonl" => &mut files.files,
        "entities.jsonl" => &mut files.entities,
        "externals.jsonl" => &mut files.externals,
        "relations.jsonl" => &mut files.relations,
        "syntax.jsonl" => &mut files.syntax,
        "gaps.jsonl" => &mut files.gaps,
        _ => panic!("no snapshot file {name}"),
    }
}

/// `files` with one of its files rewritten by `edit`, which must change it.
pub(super) fn with(
    mut files: SnapshotFiles,
    name: &str,
    edit: impl Fn(&str) -> String,
) -> SnapshotFiles {
    let slot = slot(&mut files, name);
    let before = String::from_utf8(slot.take().unwrap_or_default()).expect("utf-8");
    let after = edit(&before);
    assert_ne!(before, after, "the edit changed nothing in {name}");
    *slot = Some(after.into_bytes());
    files
}

/// `files` with `rows` appended to one table.
pub(super) fn appended(files: SnapshotFiles, name: &str, rows: &[&str]) -> SnapshotFiles {
    with(files, name, |t| {
        rows.iter().fold(t.to_owned(), |mut out, row| {
            out.push_str(row);
            out.push('\n');
            out
        })
    })
}

/// Lines as a JSON Lines file: each followed by a newline.
pub(super) fn joined(lines: &[&str]) -> String {
    lines.iter().fold(String::new(), |mut out, line| {
        out.push_str(line);
        out.push('\n');
        out
    })
}

pub(super) fn codes(diagnostics: &[Diagnostic]) -> Vec<(&'static str, &'static str)> {
    diagnostics.iter().map(|d| (d.file, d.code)).collect()
}

pub(super) fn check(files: &SnapshotFiles) -> Vec<(&'static str, &'static str)> {
    codes(&validate::validate(files, None).expect("own version"))
}

pub(super) fn check_with_root(files: &SnapshotFiles) -> Vec<(&'static str, &'static str)> {
    let root = FsSource::new(&fixture("rust-basic")).expect("root");
    codes(&validate::validate(files, Some(&root)).expect("own version"))
}
