//! A readable account of the file dependencies that one of two snapshots has and the other lacks.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Display, Write as _};

use gosanja_core::diff::Compared;
use gosanja_schema::diff::{Excluded, Manifest, Side as DiffSide};
use gosanja_schema::snapshot::Context;

mod graph;
use graph::{FileGraph, tests_comparable};

/// Dependencies grouped by the file they reach, each with a line per file it comes from.
#[derive(Default)]
struct Listing<'a> {
    targets: BTreeMap<&'a str, Vec<String>>,
}

impl<'a> Listing<'a> {
    fn add(&mut self, to: &'a str, line: String) {
        self.targets.entry(to).or_default().push(line);
    }

    fn write(
        &self,
        out: &mut fmt::Formatter<'_>,
        title: &str,
        present: &FileGraph<'_>,
        absent: &FileGraph<'_>,
        only_here: &str,
    ) -> fmt::Result {
        let count: usize = self.targets.values().map(Vec::len).sum();
        writeln!(out, "\n{title}: {count}")?;
        for (target, lines) in &self.targets {
            writeln!(
                out,
                "  {target}{}",
                mark(present, absent, target, only_here)
            )?;
            for line in lines {
                writeln!(out, "    {line}")?;
            }
        }
        Ok(())
    }
}

/// The dependencies `present` has and `absent` lacks, by how much their absence says.
#[derive(Default)]
struct Differences<'a> {
    settled: Listing<'a>,
    tests: Listing<'a>,
    possible: Listing<'a>,
}

impl<'a> Differences<'a> {
    fn new(present: &FileGraph<'a>, absent: &FileGraph<'a>, only_here: &str) -> Self {
        let mut result = Self::default();
        for (&(from, to), dependency) in &present.dependencies {
            let other = absent.dependencies.get(&(from, to));
            if other.is_some_and(|other| {
                dependency.first_production.is_none() || other.first_production.is_some()
            }) {
                continue;
            }
            let site = dependency.first_production.unwrap_or(dependency.first);
            let mut line = format!(
                "{}:{}{}",
                site.file(),
                site.range().start().0 + 1,
                mark(present, absent, from, only_here)
            );
            let mut reasons = Vec::new();
            let had_both = ![from, to]
                .into_iter()
                .any(|path| is_only_in(present, absent, path));
            // Without one of its files there was no dependency, whatever else is missing.
            if had_both {
                let incomplete = [from, to]
                    .into_iter()
                    .filter(|path| absent.may_miss(present, path))
                    .collect::<Vec<_>>()
                    .join(", ");
                if !incomplete.is_empty() {
                    reasons.push(format!(
                        "{} snapshot lacks facts of {incomplete}",
                        absent.name
                    ));
                }
                let ambiguous = absent
                    .is_ambiguous(from, to)
                    .then_some("has several definitions of the name");
                for reason in absent
                    .unlinked_in(present, from)
                    .into_iter()
                    .chain(ambiguous)
                {
                    reasons.push(format!("{} snapshot {reason}", absent.name));
                }
            }
            if other.is_some() {
                let _ = write!(line, " ({} snapshot: tests only)", absent.name);
                let unmarked = [from, to]
                    .into_iter()
                    .filter(|path| present.withheld_marks(absent, path))
                    .collect::<Vec<_>>()
                    .join(", ");
                if !unmarked.is_empty() {
                    reasons.push(format!(
                        "{} snapshot lacks test marks of {unmarked}",
                        present.name
                    ));
                }
            }
            if !reasons.is_empty() {
                let _ = write!(line, " ({})", reasons.join("; "));
                result.possible.add(to, line);
            } else if dependency.first_production.is_some() {
                result.settled.add(to, line);
            } else if present.may_miss_production(from, to) {
                line.push_str(" (seen in tests only)");
                result.settled.add(to, line);
            } else {
                result.tests.add(to, line);
            }
        }
        result
    }
}

/// Whether `absent` had no file `path` of `present`, rather than no facts of it.
fn is_only_in(present: &FileGraph<'_>, absent: &FileGraph<'_>, path: &str) -> bool {
    !absent.files.contains_key(path) && !absent.may_miss(present, path)
}

/// `only_here` when only `present` has the file, to follow its path.
fn mark<'m>(
    present: &FileGraph<'_>,
    absent: &FileGraph<'_>,
    path: &str,
    only_here: &'m str,
) -> &'m str {
    if is_only_in(present, absent, path) {
        only_here
    } else {
        ""
    }
}

/// The number of files that only `present` has, and of those that `absent` may have missed.
fn only_in(present: &FileGraph<'_>, absent: &FileGraph<'_>) -> (usize, usize) {
    let missing = || {
        present
            .files
            .keys()
            .filter(|path| !absent.files.contains_key(*path))
    };
    let open = missing()
        .filter(|path| absent.may_miss(present, path))
        .count();
    (missing().count() - open, open)
}

fn write_gaps(out: &mut fmt::Formatter<'_>, old: &DiffSide, new: &DiffSide) -> fmt::Result {
    let total = |side: &DiffSide| side.gaps.values().sum::<u64>();
    write!(out, "gaps: {} -> {}", total(old), total(new))?;
    let kinds: BTreeSet<_> = old.gaps.keys().chain(new.gaps.keys()).collect();
    let mut separator = " (";
    for kind in kinds {
        let count = |side: &DiffSide| side.gaps.get(kind).copied().unwrap_or(0);
        if count(old) != count(new) {
            write!(out, "{separator}{kind} {} -> {}", count(old), count(new))?;
            separator = ", ";
        }
    }
    writeln!(out, "{}", if separator == ", " { ")" } else { "" })
}

/// The build each scope of a side shows, where the adapter told it, by path and adapter.
fn contexts(side: &DiffSide) -> BTreeMap<(&str, &str), &Context> {
    let scopes = side.scopes.iter().flatten();
    scopes
        .map(|scope| (scope.path.as_str(), &scope.adapter, &scope.context))
        .chain([(".", &side.adapter, &side.context)])
        .filter_map(|(path, adapter, context)| {
            Some(((path, adapter.as_ref()?.name.as_str()), context.as_ref()?))
        })
        .collect()
}

/// Says so when the snapshots show different builds of a scope: what only one of the builds has
/// is then a difference, though the project did not change.
pub(super) fn different_builds(manifest: &Manifest) -> Option<String> {
    let new = contexts(&manifest.new);
    let different: Vec<_> = contexts(&manifest.old)
        .into_iter()
        .filter_map(|(scope, old)| {
            let new = new.get(&scope).filter(|new| **new != old)?;
            let of = if manifest.old.scopes.is_some() {
                format!("{}@{} ", scope.1, scope.0)
            } else {
                String::new()
            };
            Some(format!("{of}{old} -> {new}"))
        })
        .collect();
    (!different.is_empty()).then(|| {
        format!(
            "different builds: {}; what only one of them has is among the differences",
            different.join(", ")
        )
    })
}

/// Describes a comparison for a person. The rows of the diff stay the complete account.
pub(super) struct Summary<'a>(pub(super) &'a Compared);

impl Display for Summary<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Compared {
            old: old_snapshot,
            new: new_snapshot,
            comparison,
        } = self.0;
        let manifest = &comparison.manifest;
        let separate_tests = tests_comparable(old_snapshot, new_snapshot);
        let old = FileGraph::new("old", old_snapshot, separate_tests);
        let new = FileGraph::new("new", new_snapshot, separate_tests);
        let added = Differences::new(&new, &old, " (new file)");
        let removed = Differences::new(&old, &new, " (removed file)");
        if let Some(line) = different_builds(manifest) {
            writeln!(f, "{line}")?;
        }
        let (files_added, maybe_added) = only_in(&new, &old);
        let (files_removed, maybe_removed) = only_in(&old, &new);
        write!(f, "files: {files_added} added, {files_removed} removed")?;
        if maybe_added + maybe_removed > 0 {
            write!(
                f,
                ", {maybe_added} possibly added, {maybe_removed} possibly removed"
            )?;
        }
        writeln!(f)?;
        let entities = &manifest.counts.entities;
        writeln!(
            f,
            "entities: {} added, {} removed, {} changed",
            entities.added, entities.removed, entities.changed
        )?;
        write_gaps(f, &manifest.old, &manifest.new)?;
        if !manifest.not_compared.is_empty() {
            let names: Vec<_> = manifest
                .not_compared
                .iter()
                .map(|layer| match layer {
                    Excluded::Build => "build",
                    Excluded::Calls => "calls",
                    Excluded::Syntax => "syntax",
                    Excluded::Test => "test marks",
                })
                .collect();
            writeln!(f, "not compared: {}", names.join(", "))?;
        }
        for (unlisted, old, new) in [
            (
                "references to a target without one definition file",
                old.unplaced,
                new.unplaced,
            ),
            (
                "references without an owner and imports without a module",
                old.unlinked(),
                new.unlinked(),
            ),
        ] {
            if old + new > 0 {
                writeln!(f, "{unlisted}, not listed: {old} -> {new}")?;
            }
        }
        if !separate_tests {
            writeln!(
                f,
                "tests are not told apart: the snapshots have different syntax or build layers"
            )?;
        }

        for (verb, differences, present, absent, only_here) in [
            ("added", &added, &new, &old, " (new file)"),
            ("removed", &removed, &old, &new, " (removed file)"),
        ] {
            differences.settled.write(
                f,
                &format!("file dependencies {verb}"),
                present,
                absent,
                only_here,
            )?;
            for (listing, title) in [
                (
                    &differences.tests,
                    format!("file dependencies {verb}, tests only"),
                ),
                (
                    &differences.possible,
                    format!("file dependencies possibly {verb}"),
                ),
            ] {
                if !listing.targets.is_empty() {
                    listing.write(f, &title, present, absent, only_here)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
