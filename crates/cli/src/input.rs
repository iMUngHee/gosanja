use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use gosanja_core::bundle::{Input, SnapshotInputRefused};
use gosanja_core::validate::{self, ReadSnapshot};
use gosanja_core::write::SnapshotFiles;

use crate::command::{Failure, INPUT_FAILED, REFUSED, fail};

pub(super) struct Checked {
    pub(super) snapshot: ReadSnapshot,
    pub(super) snapshot_id: String,
    pub(super) read_us: u128,
    pub(super) validate_us: u128,
    pub(super) hash_us: u128,
}

pub(super) fn checked(path: &Path) -> Result<Checked, Failure> {
    read(path).map(|(snapshot, _, _)| snapshot)
}

/// Only graph-bound attachments can supply context. A loose policy next to a
/// directory snapshot may have been written for a different revision.
pub(super) fn checked_with_optional_policy(
    path: &Path,
) -> Result<(Checked, Option<String>), Failure> {
    let (snapshot, mut input, files) = read(path)?;
    let failed = |error| fail(INPUT_FAILED, format!("{}: {error}", path.display()));
    let policy = if input.structure_layout().map_err(failed)?
        == gosanja_core::bundle::StructureLayout::Attached
    {
        Some(input.attached_policy(&files).map_err(failed)?)
    } else {
        None
    };
    Ok((snapshot, policy))
}

pub(super) fn checked_with_policy(path: &Path) -> Result<(Checked, (Instant, String)), Failure> {
    let (snapshot, mut input, files) = read(path)?;
    let start = Instant::now();
    let policy = input
        .attached_policy(&files)
        .map_err(|error| fail(INPUT_FAILED, format!("{}: {error}", path.display())))?;
    Ok((snapshot, (start, policy)))
}

/// The stored text of each file, by path.
pub(super) type Sources = BTreeMap<String, Vec<u8>>;

/// Reads a snapshot and the sources stored with it, if there are any.
pub(super) fn checked_with_sources(path: &Path) -> Result<(Checked, Option<Sources>), Failure> {
    let (checked, mut input, _) = read(path)?;
    let sources = input
        .read_sources(&checked.snapshot.files)
        .map_err(|error| fail(INPUT_FAILED, format!("{}: {error}", path.display())))?;
    Ok((checked, sources))
}

fn read(path: &Path) -> Result<(Checked, Input, SnapshotFiles), Failure> {
    let mut phase = Instant::now();
    let mut input = Input::open(path).map_err(|error| {
        let code = if SnapshotInputRefused::matches(&error) {
            REFUSED
        } else {
            INPUT_FAILED
        };
        fail(code, format!("{}: {error}", path.display()))
    })?;
    let mut files = input.read_manifest();
    let manifest_read = phase.elapsed();
    let refuse = |error| fail(REFUSED, format!("{}: {error}", path.display()));
    phase = Instant::now();
    validate::check_version(&files).map_err(refuse)?;
    let version_check = phase.elapsed();
    phase = Instant::now();
    input.read_tables(&mut files);
    let table_read = phase.elapsed();
    phase = Instant::now();
    let snapshot = validate::read_checked(&files, None).map_err(refuse)?;
    let snapshot_check = phase.elapsed();
    if snapshot.diagnostics.is_empty() {
        let phase = Instant::now();
        let snapshot_id = files.snapshot_id();
        let hash_us = phase.elapsed().as_micros();
        return Ok((
            Checked {
                snapshot,
                snapshot_id,
                read_us: (manifest_read + table_read).as_micros(),
                validate_us: (version_check + snapshot_check).as_micros(),
                hash_us,
            },
            input,
            files,
        ));
    }
    let diagnostics = snapshot
        .diagnostics
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    Err(fail(
        INPUT_FAILED,
        format!("{}: {diagnostics}", path.display()),
    ))
}
