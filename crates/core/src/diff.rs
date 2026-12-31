//! In-memory comparison of two snapshots.
mod candidates;
mod entities;
mod externals;
mod pair;
mod relations;
mod similarity;
#[cfg(test)]
mod tests;
use crate::bundle::{Input, SnapshotInputRefused};
use crate::validate::{Diagnostic, ReadSnapshot};
use crate::write::SnapshotFiles;
use gosanja_schema::{
    diff::{
        self, Change, Counts, Excluded, Manifest, Side, coverage::ScopedSide,
        observations::scoped_facts,
    },
    snapshot::{COMPOSITE_SCHEMA_VERSION, LayerState, Scope, Tool},
};
use std::collections::BTreeMap;
use std::path::Path;

pub use crate::comparison::Comparison;

/// Why a snapshot pair could not be compared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompareError {
    /// The snapshot schema is incompatible with this reader.
    SchemaVersion(String),
    /// A snapshot contains a number of scopes other than one.
    ScopeCount(usize),
    /// The first diagnostic from snapshot validation.
    Invalid(Diagnostic),
}

impl std::fmt::Display for CompareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SchemaVersion(version) => write!(f, "unsupported snapshot schema {version}"),
            Self::ScopeCount(count) => write!(f, "expected one scope, found {count}"),
            Self::Invalid(diagnostic) => diagnostic.fmt(f),
        }
    }
}

impl std::error::Error for CompareError {}

fn single_scope(snapshot: &ReadSnapshot) -> Result<&Scope, CompareError> {
    let manifest = snapshot
        .manifest
        .as_ref()
        .expect("validated snapshot has a manifest");
    match manifest.scopes.as_slice() {
        [scope] => Ok(scope),
        scopes => Err(CompareError::ScopeCount(scopes.len())),
    }
}

fn side(snapshot: &ReadSnapshot) -> Result<(Side, &Scope), CompareError> {
    let scope = single_scope(snapshot)?;
    Ok((describe_side(snapshot, Some(scope)), scope))
}

fn describe_side(snapshot: &ReadSnapshot, legacy: Option<&Scope>) -> Side {
    let manifest = snapshot
        .manifest
        .as_ref()
        .expect("validated snapshot has a manifest");
    let mut gaps = BTreeMap::new();
    for (_, gap) in &snapshot.gaps {
        let name = serde_json::to_value(gap.gap).expect("gap kind is a string");
        *gaps
            .entry(
                name.as_str()
                    .expect("serialized gap kind is a JSON string")
                    .to_owned(),
            )
            .or_default() += 1;
    }
    Side {
        schema: manifest.schema.clone(),
        project: manifest.project.clone(),
        adapter: legacy.and_then(|scope| scope.adapter.clone()),
        context: legacy.and_then(|scope| scope.context.clone()),
        layers: legacy.map(|scope| scope.layers),
        builds: legacy.map(|scope| scope.builds.clone()),
        counts: manifest.counts,
        gaps,
        scopes: legacy.is_none().then(|| manifest.scopes.clone()),
    }
}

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

/// The comparisons left out, as `spec/diff.md` ("What is not compared") decides them, sorted.
fn not_compared(
    old_snapshot: &ReadSnapshot,
    old_scope: &Scope,
    new_snapshot: &ReadSnapshot,
    new_scope: &Scope,
) -> Vec<Excluded> {
    let present = |state| state == LayerState::Present;
    let not_comparable = |old, new| {
        old == LayerState::NotRequested
            || new == LayerState::NotRequested
            || present(old) != present(new)
    };
    let mut excluded = Vec::new();
    if present(old_scope.layers.build) || present(new_scope.layers.build) {
        excluded.push(Excluded::Build);
    }
    let old_calls = present(old_scope.layers.calls);
    let new_calls = present(new_scope.layers.calls);
    if not_comparable(old_scope.layers.calls, new_scope.layers.calls)
        || (old_calls
            && new_calls
            && (!old_scope
                .builds
                .iter()
                .all(|build| new_scope.builds.contains(build))
                || !new_scope
                    .builds
                    .iter()
                    .all(|build| old_scope.builds.contains(build))))
    {
        excluded.push(Excluded::Calls);
    }
    if not_comparable(old_scope.layers.syntax, new_scope.layers.syntax) {
        excluded.push(Excluded::Syntax);
    }
    let marked = |snapshot: &ReadSnapshot| {
        snapshot.entities.iter().any(|(_, e)| e.test.is_some())
            || snapshot.files.iter().any(|(_, f)| f.test.is_some())
    };
    if marked(old_snapshot) || marked(new_snapshot) {
        excluded.push(Excluded::Test);
    }
    excluded
}

pub(crate) fn compare_rows(
    old_snapshot: &ReadSnapshot,
    new_snapshot: &ReadSnapshot,
    old_symbols: &crate::validate::SymbolIndex,
    new_symbols: &crate::validate::SymbolIndex,
) -> Result<Comparison, CompareError> {
    if old_snapshot.is_composite() || new_snapshot.is_composite() {
        return Ok(compare_scoped(old_snapshot, new_snapshot));
    }
    let (old, old_scope) = side(old_snapshot)?;
    let (new, new_scope) = side(new_snapshot)?;
    let excluded = not_compared(old_snapshot, old_scope, new_snapshot, new_scope);
    let pairs = pair::pairs(old_snapshot, new_snapshot);
    let reverse = pairs.iter().map(|(&old, &new)| (new, old)).collect();
    let entities = entities::changes(
        old_snapshot,
        new_snapshot,
        &pairs,
        !excluded.contains(&Excluded::Syntax),
    );
    let externals =
        externals::changes(old_snapshot, new_snapshot, &pairs, old_symbols, new_symbols);
    let old_effective = relations::effective(old_snapshot, &excluded);
    let new_effective = relations::effective(new_snapshot, &excluded);
    let old_relations =
        relations::SideRelations::new(old_snapshot, &pairs, true, &old_effective, old_symbols);
    let new_relations =
        relations::SideRelations::new(new_snapshot, &reverse, false, &new_effective, new_symbols);
    let mut relations: Vec<_> = old_relations
        .differences(&new_relations, Change::Removed)
        .chain(new_relations.differences(&old_relations, Change::Added))
        .collect();
    relations::order(&mut relations);
    let weights = diff::WEIGHTS;
    let candidates = candidates::rank(
        old_snapshot,
        new_snapshot,
        &pairs,
        &reverse,
        (&old_effective, &new_effective),
        weights,
    );
    let counts = Counts {
        entities: entities::counts(&entities),
        externals: externals::counts(&externals),
        relations: relations::counts(&relations),
        candidates: candidates.len(),
    };
    let manifest = Manifest {
        format: diff::FORMAT.into(),
        schema: diff::SCHEMA_VERSION.to_string(),
        tool: Tool {
            name: "gosanja".into(),
            version: env!("CARGO_PKG_VERSION").into(),
        },
        weights,
        old,
        new,
        counts,
        packages_added: new_relations
            .packages
            .difference(&old_relations.packages)
            .cloned()
            .collect(),
        packages_removed: old_relations
            .packages
            .difference(&new_relations.packages)
            .cloned()
            .collect(),
        not_compared: excluded,
        coverage: None,
    };
    Ok(Comparison {
        manifest,
        entities,
        externals,
        relations,
        candidates,
        pairs: pairs
            .into_iter()
            .map(|(old_key, new_key)| (old_key.into(), new_key.into()))
            .collect(),
    })
}

fn compare_scoped(old: &ReadSnapshot, new: &ReadSnapshot) -> Comparison {
    let old_rows = old.rows().expect("validated old snapshot");
    let new_rows = new.rows().expect("validated new snapshot");
    let mut result = scoped_facts(&old_rows, &new_rows);
    let reverse = result.pairs.iter().map(|(&a, &b)| (b, a)).collect();
    let weights = diff::WEIGHTS;
    let candidates = candidates::rank_in_scopes(
        old,
        new,
        &result.pairs,
        &reverse,
        (&result.effective[0], &result.effective[1]),
        weights,
        Some(&candidates::CandidateScope {
            sides: [
                ScopedSide::new(old_rows.manifest),
                ScopedSide::new(new_rows.manifest),
            ],
            eligible: &result.eligible,
        }),
    );
    relations::order(&mut result.relations);
    let manifest = Manifest {
        format: diff::FORMAT.to_owned(),
        schema: diff::SCOPED_DIFF_VERSION.to_string(),
        tool: Tool {
            name: "gosanja".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
        },
        weights,
        old: describe_side(old, None),
        new: describe_side(new, None),
        counts: Counts {
            entities: entities::counts(&result.entities),
            externals: externals::counts(&result.externals),
            relations: relations::counts(&result.relations),
            candidates: candidates.len(),
        },
        packages_added: result.packages_added,
        packages_removed: result.packages_removed,
        not_compared: result.not_compared,
        coverage: Some(result.coverage),
    };
    Comparison {
        manifest,
        entities: result.entities,
        externals: result.externals,
        relations: result.relations,
        candidates,
        pairs: result
            .pairs
            .into_iter()
            .map(|(a, b)| (a.to_owned(), b.to_owned()))
            .collect(),
    }
}
