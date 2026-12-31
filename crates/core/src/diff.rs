//! Reads and validates two snapshots and compares them.
#[cfg(test)]
mod tests;
use crate::bundle::{Input, SnapshotInputRefused};
use crate::changes::{compare_rows, single_scope};
use crate::validate::{Diagnostic, ReadSnapshot};
use crate::write::SnapshotFiles;
use gosanja_schema::snapshot::COMPOSITE_SCHEMA_VERSION;
use std::path::Path;

pub use crate::changes::CompareError;
pub use crate::comparison::Comparison;

/// A comparison with the validated snapshots it describes.
#[derive(Debug)]
pub struct Compared {
    pub old: ReadSnapshot,
    pub new: ReadSnapshot,
    pub comparison: Comparison,
}

/// Validate and compare two snapshots without reading source files.
///
/// # Errors
/// Returns a version or scope refusal, or a diagnostic for an invalid input.
pub fn compare(old: &Path, new: &Path) -> Result<Comparison, CompareError> {
    compare_snapshots(old, new).map(|compared| compared.comparison)
}

/// Compare two snapshots as [`compare`] does and keep the rows that were read.
///
/// # Errors
/// Returns a version or scope refusal, or a diagnostic for an invalid input.
pub fn compare_snapshots(old: &Path, new: &Path) -> Result<Compared, CompareError> {
    compare_inputs(old, new, |files, input| input.read_tables(files))
}

fn compare_inputs(
    old: &Path,
    new: &Path,
    load_tables: impl Fn(&mut SnapshotFiles, &mut Input),
) -> Result<Compared, CompareError> {
    use crate::validate;
    use gosanja_schema::compat::Refusal;
    let prepare = |path| {
        let mut input = Input::open(path).map_err(|error| {
            CompareError::Invalid(Diagnostic {
                file: "bundle.json",
                line: None,
                code: if SnapshotInputRefused::matches(&error) {
                    "comparison-kind"
                } else {
                    "bundle"
                },
                detail: error.to_string(),
            })
        })?;
        let files = input.read_manifest();
        let (rows, acceptance) = validate::read_manifest(&files, COMPOSITE_SCHEMA_VERSION)
            .map_err(|err| {
                let (Refusal::Major { writer, .. } | Refusal::UnstableMinor { writer, .. }) = err;
                CompareError::SchemaVersion(writer.to_string())
            })?;
        Ok((input, files, rows, acceptance))
    };
    let (old_input, old_files, old_rows, old_mode) = prepare(old)?;
    let (new_input, new_files, new_rows, new_mode) = prepare(new)?;
    for rows in [&old_rows, &new_rows] {
        if let Some(diagnostic) = rows.diagnostics.first() {
            return Err(CompareError::Invalid(diagnostic.clone()));
        }
        if !rows.is_composite() {
            single_scope(rows)?;
        }
    }
    let load = |mut input, mut files: SnapshotFiles, rows, acceptance| {
        load_tables(&mut files, &mut input);
        let rows = validate::read_tables(rows, &files, acceptance);
        let (rows, symbols) = validate::checked(rows, &files, None);
        if let Some(diagnostic) = rows.diagnostics.first() {
            return Err(CompareError::Invalid(diagnostic.clone()));
        }
        Ok((rows, symbols))
    };
    let (left, old_symbols) = load(old_input, old_files, old_rows, old_mode)?;
    let (right, new_symbols) = load(new_input, new_files, new_rows, new_mode)?;
    let comparison = compare_rows(&left, &right, &old_symbols, &new_symbols)?;
    Ok(Compared {
        old: left,
        new: right,
        comparison,
    })
}
