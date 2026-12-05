use gosanja_core::write::{self, FsSource, SnapshotFiles, SourceReader};
use gosanja_core::{publish, validate};

use crate::command::{Failure, INPUT_FAILED, Options, REFUSED, VALIDATION_FAILED, fail, usage};

pub(super) fn validate(options: &Options) -> Result<(), Failure> {
    let [snapshot] = options.positional.as_slice() else {
        return Err(usage("validate takes one snapshot directory"));
    };
    // The version is decided from the manifest alone, before any table is opened and before
    // the root is resolved; unreadable tables become diagnostics, reported after that.
    let mut files = SnapshotFiles::read_manifest(snapshot);
    validate::check_version(&files)
        .map_err(|refusal| fail(REFUSED, format!("{}: {refusal}", snapshot.display())))?;
    files.read_tables(snapshot);
    let sources = match options.get("--root") {
        Some(root) => Some(FsSource::new(root).map_err(|e| {
            fail(
                INPUT_FAILED,
                format!("cannot read the root {}: {e}", root.display()),
            )
        })?),
        None => None,
    };
    let diagnostics = validate::validate(&files, sources.as_ref().map(|s| s as &dyn SourceReader))
        .map_err(|refusal| fail(REFUSED, format!("{}: {refusal}", snapshot.display())))?;
    if diagnostics.is_empty() {
        return Ok(());
    }
    for diagnostic in &diagnostics {
        eprintln!("{}: {diagnostic}", snapshot.display());
    }
    Err(fail(
        VALIDATION_FAILED,
        format!("{} problem(s) in {}", diagnostics.len(), snapshot.display()),
    ))
}

/// Compares two snapshots and publishes the diff. Nothing is written unless both inputs are
/// readable, of this engine's schema, valid and of one scope each.
pub(super) fn diff(options: &Options) -> Result<(), Failure> {
    let [old, new] = options.positional.as_slice() else {
        return Err(usage("diff takes two snapshot directories"));
    };
    let out = options.require("--out")?;
    let comparison = gosanja_core::diff::compare(old, new).map_err(|e| {
        let code = match e {
            gosanja_core::diff::CompareError::Invalid(_) => INPUT_FAILED,
            _ => REFUSED,
        };
        fail(code, e.to_string())
    })?;
    publish::publish_guarded(&[old, new], gosanja_schema::diff::FORMAT, out, |stage| {
        write::write_diff(stage, &comparison)
    })
    .map_err(|e| fail(e.exit_code(), e.to_string()))
}
