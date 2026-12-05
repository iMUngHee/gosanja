use std::fmt::Write as _;
use std::path::Path;
use std::time::Instant;

use gosanja_core::bundle::Input;
use gosanja_core::validate::{self, ReadSnapshot};
use gosanja_core::write::SnapshotFiles;
use sha2::{Digest, Sha256};

use crate::command::{Failure, INPUT_FAILED, REFUSED, fail};

pub(super) struct Checked {
    pub(super) snapshot: ReadSnapshot,
    pub(super) snapshot_id: Option<String>,
    pub(super) read_us: u128,
    pub(super) validate_us: u128,
    pub(super) hash_us: u128,
}

pub(super) fn checked(path: &Path, include_identity: bool) -> Result<Checked, Failure> {
    let mut phase = Instant::now();
    let mut input = Input::open(path)
        .map_err(|error| fail(INPUT_FAILED, format!("{}: {error}", path.display())))?;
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
        let snapshot_id = include_identity.then(|| snapshot_id(&files));
        let hash_us = phase.elapsed().as_micros();
        return Ok(Checked {
            snapshot,
            snapshot_id,
            read_us: (manifest_read + table_read).as_micros(),
            validate_us: (version_check + snapshot_check).as_micros(),
            hash_us,
        });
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

fn snapshot_id(files: &SnapshotFiles) -> String {
    let mut digest = Sha256::new();
    for (name, bytes) in files.named() {
        digest.update(name.as_bytes());
        digest.update([0, u8::from(bytes.is_some())]);
        if let Some(bytes) = bytes {
            digest.update((bytes.len() as u64).to_be_bytes());
            digest.update(bytes);
        }
    }
    let mut snapshot_id = String::from("sha256:");
    for byte in digest.finalize() {
        write!(snapshot_id, "{byte:02x}").expect("writing to a String cannot fail");
    }
    snapshot_id
}
