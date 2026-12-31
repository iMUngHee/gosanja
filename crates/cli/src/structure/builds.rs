use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};
use std::path::Path;

use gosanja_schema::position::Range;
use gosanja_schema::snapshot::{Context, GapKind, GapRow, Layer, LayerState, Scope};

use super::{Candidate, Checked, Inputs, checked, evaluate, projection::Source, report};
use crate::command::{Failure, INPUT_FAILED, Options, fail, usage, written};

fn base_skip(gap: &GapRow) -> bool {
    gap.gap == GapKind::SkippedFile && gap.layer == Some(Layer::Base)
}

// A skipped file has no digest. Compare the inventory as well as every
// available hash, including overlaps that do not involve the first build.
fn documents<'a>(
    builds: &'a [Checked],
    previous: bool,
    unreported: &mut Vec<report::Unreported<'a>>,
) -> Result<super::projection::Observed<'a>, Failure> {
    let mut observed = super::projection::Observed::default();
    let mut hashes = BTreeMap::new();
    let mut inventories = BTreeMap::new();
    let mut union = BTreeSet::new();
    for build in builds {
        let snapshot = &build.snapshot;
        let mut paths = BTreeSet::new();
        for (_, file) in &snapshot.files {
            paths.insert(file.path.as_str());
            if let Some(old) = hashes.insert(file.path.as_str(), &file.sha256)
                && old != &file.sha256
            {
                return Err(fail(
                    INPUT_FAILED,
                    format!("different SHA-256 for {:?} across builds", file.path),
                ));
            }
        }
        let mut excluded = BTreeMap::<&str, Vec<Range>>::new();
        for (_, gap) in &snapshot.gaps {
            if base_skip(gap)
                && gap.code.as_deref() == Some("build-constraint")
                && let Some(path) = gap.file.as_deref()
            {
                if let Some(range) = gap.range {
                    if !paths.contains(path) {
                        return Err(fail(
                            INPUT_FAILED,
                            format!("excluded region without a document for {path:?}"),
                        ));
                    }
                    excluded.entry(path).or_default().push(range);
                    continue;
                }
                if !paths.contains(path) {
                    continue;
                }
                return Err(fail(
                    INPUT_FAILED,
                    format!("conflicting build coverage for {path:?}"),
                ));
            }
        }
        for &path in &paths {
            observed
                .entry(path)
                .or_default()
                .push(excluded.remove(path).unwrap_or_default());
        }
        paths.extend(
            snapshot
                .gaps
                .iter()
                .filter(|(_, gap)| base_skip(gap))
                .filter_map(|(_, gap)| gap.file.as_deref()),
        );
        union.extend(paths.iter().copied());
        let context = build_scope(build)?.context.as_ref().expect("checked build");
        inventories.insert(context, paths);
    }
    // A macro can introduce a file without leaving a skipped-file row on
    // another target. Require a common checked source before trusting a
    // partial inventory, and preserve the uncertainty in the report.
    if inventories.values().any(|paths| paths.len() != union.len()) {
        if !observed
            .values()
            .any(|instances| instances.len() == builds.len())
        {
            return Err(fail(
                INPUT_FAILED,
                "different source inventories without a common indexed file across builds",
            ));
        }
        for (context, paths) in inventories {
            unreported.extend(union.difference(&paths).map(|&path| report::Unreported {
                previous,
                context,
                path,
            }));
        }
    }
    Ok(observed)
}

pub(super) fn compare(
    current: &Checked,
    previous: Option<&Checked>,
    timed: bool,
) -> Result<(), Failure> {
    let Some(previous) = previous else {
        return Ok(());
    };
    for scope in &current.manifest().scopes {
        let Some(old) = previous
            .manifest()
            .scopes
            .iter()
            .find(|old| match (&old.id, &scope.id) {
                (Some(left), Some(right)) => left == right,
                _ => {
                    old.path == scope.path
                        && old.adapter.as_ref().map(|a| &a.name)
                            == scope.adapter.as_ref().map(|a| &a.name)
                }
            })
        else {
            continue;
        };
        match (&old.context, &scope.context) {
            (Some(before), Some(after)) if before != after => {
                return Err(fail(
                    INPUT_FAILED,
                    format!(
                        "different builds at {}: --previous {before}, current {after}. Index both with the same target and features.",
                        scope.identity()
                    ),
                ));
            }
            // Timings are one JSON object on stderr and include both manifests' scopes.
            (None, Some(_)) | (Some(_), None) if !timed => {
                writeln!(io::stderr().lock(), "gosanja: build context missing on one side at {}. Check that both snapshots used the same target and features.", scope.identity())
                    .map_err(|error|fail(INPUT_FAILED, error.to_string()))?;
            }
            _ => (),
        }
    }
    Ok(())
}

fn build_scope(build: &Checked) -> Result<&Scope, Failure> {
    let manifest = build.manifest();
    if let [scope] = manifest.scopes.as_slice()
        && !manifest.is_composite()
        && scope.adapter.is_some()
        && scope.layers.base == LayerState::Present
        && scope.context.is_some()
    {
        return Ok(scope);
    }
    Err(fail(
        INPUT_FAILED,
        "--also needs single-scope adapter snapshots with a recorded build target and a present base layer",
    ))
}

fn by_selection(builds: &[Checked]) -> Result<BTreeMap<&Context, &Checked>, Failure> {
    let mut index = BTreeMap::new();
    let Some(reference) = builds.first() else {
        return Ok(index);
    };
    let first = build_scope(reference)?;
    for build in builds {
        let scope = build_scope(build)?;
        if scope.path != first.path
            || scope.adapter != first.adapter
            || scope.indexers != first.indexers
            || build.manifest().tool != reference.manifest().tool
        {
            return Err(fail(
                INPUT_FAILED,
                "builds of one source must use the same scope, adapter, indexers and engine",
            ));
        }
        let key = scope.context.as_ref().expect("checked build");
        if index.insert(key, build).is_some() {
            return Err(fail(
                INPUT_FAILED,
                format!("duplicate build selection {key}"),
            ));
        }
    }
    Ok(index)
}

pub(super) fn run(path: &Path, options: &Options) -> Result<(), Failure> {
    let count = options.all("--previous").count();
    if count != 0 && count != 1 + options.all("--also").count() {
        return Err(usage("give one --previous per build or none"));
    }
    let Candidate {
        current,
        policy,
        policy_id,
        ..
    } = Candidate::read(path, options)?;
    let mut builds = vec![current];
    for extra in options.all("--also") {
        builds.push(checked(extra)?);
    }
    let previous = options
        .all("--previous")
        .map(checked)
        .collect::<Result<Vec<_>, _>>()?;
    let current = by_selection(&builds)?;
    let prior = by_selection(&previous)?;
    let mut unreported = Vec::new();
    let observed = documents(&builds, false, &mut unreported)?;
    let baseline = documents(&previous, true, &mut unreported)?;
    if !prior.is_empty() && current.keys().ne(prior.keys()) {
        return Err(fail(
            INPUT_FAILED,
            "--previous selections must match the current builds",
        ));
    }
    let mut reports = Vec::new();
    for (key, build) in current {
        let old = prior.get(&key).copied();
        let report = evaluate(
            &policy,
            Source {
                snapshot: &build.snapshot,
                observed: Some(&observed),
            },
            old.map(|item| Source {
                snapshot: &item.snapshot,
                observed: Some(&baseline),
            }),
            None,
            Inputs {
                current: build.input(),
                previous: old.map(Checked::input),
            },
            Some(&policy_id),
        )?;
        reports.push(report::BuildReport {
            context: key,
            report,
        });
    }
    let status = reports
        .iter()
        .map(|build| build.report.status)
        .max()
        .expect("at least two builds");
    let unused = if unreported.iter().any(|row| !row.previous) {
        vec![]
    } else {
        report::unused(&reports)
    };
    let mut out = io::stdout().lock();
    written(
        report::text::write_builds(&reports, status, &unused, &unreported, &mut out)
            .and_then(|()| out.flush()),
    )?;
    if status.code() != 0 {
        return Err(fail(status.code(), ""));
    }
    Ok(())
}
