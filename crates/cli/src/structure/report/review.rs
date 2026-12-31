//! Extra release checks over an ordinary check report. They never change a stored report.
use std::collections::{BTreeMap, BTreeSet};

use gosanja_core::validate::ReadSnapshot;

use super::{Comparison, Report, RuleReport, Status, Violation, comparison};
use crate::structure::evidence::Direction;
use crate::structure::policy::{GroupBy, PathScope, Policy, Rule};
use crate::structure::projection;

pub(in crate::structure) struct Review<'a> {
    pub status: Status,
    pub(super) unobserved: BTreeSet<&'a str>,
    pub(super) previously_unobserved: BTreeSet<&'a str>,
    pub(super) required: BTreeMap<&'a str, FileStatus>,
    pub(super) findings: Vec<(&'a str, Finding<'a>)>,
}

#[derive(Clone, Copy)]
pub(super) enum FileStatus {
    NotIncluded,
    Excluded,
    TestExcluded,
    NotIndexed,
    Unconfirmed,
    Unplaced,
    Placed,
}

impl FileStatus {
    fn status(self) -> Status {
        match self {
            Self::NotIncluded | Self::Excluded | Self::TestExcluded => Status::Violation,
            Self::NotIndexed | Self::Unconfirmed | Self::Unplaced => Status::Indeterminate,
            Self::Placed => Status::NoObservedViolations,
        }
    }
}

fn required_files<'a>(
    paths: BTreeSet<&'a str>,
    policy: &Policy,
    snapshot: &ReadSnapshot,
    report: &Report<'_>,
) -> BTreeMap<&'a str, FileStatus> {
    if paths.is_empty() {
        return BTreeMap::new();
    }
    let mut required: BTreeMap<_, _> = paths
        .into_iter()
        .map(|path| {
            let state = match policy.scope.classify(path) {
                PathScope::Excluded => FileStatus::Excluded,
                PathScope::NotIncluded => FileStatus::NotIncluded,
                PathScope::Included => FileStatus::NotIndexed,
            };
            (path, state)
        })
        .collect();
    for (_, file) in &snapshot.files {
        if let Some(state @ FileStatus::NotIndexed) = required.get_mut(file.path.as_str()) {
            *state = if file.language.is_some() {
                FileStatus::TestExcluded
            } else {
                FileStatus::Unconfirmed
            };
        }
    }
    // Call evidence alone can add a file row. A document without a language
    // can still prove its presence through a definition or declaration.
    if required
        .values()
        .any(|state| matches!(state, FileStatus::Unconfirmed))
    {
        for (_, entity) in &snapshot.entities {
            for path in projection::definition_paths(entity) {
                if let Some(state @ FileStatus::Unconfirmed) = required.get_mut(path) {
                    *state = FileStatus::TestExcluded;
                }
            }
        }
    }
    for row in &report.rules {
        let check = row.check.as_ref().expect("review uses the full check");
        for (&path, state) in &mut required {
            if matches!(state, FileStatus::TestExcluded) && !check.excludes_test_file(path) {
                *state = FileStatus::Unplaced;
            }
        }
        // A workspace package needs a compiler witness. Declared paths alone cannot place it.
        for path in check.placed_files() {
            if let Some(state @ FileStatus::Unplaced) = required.get_mut(path)
                && !check.excludes_test_file(path)
            {
                *state = FileStatus::Placed;
            }
        }
    }
    required
}

pub(super) enum Finding<'a> {
    Placement {
        reason: &'a str,
        file: &'a str,
        in_previous: Option<bool>,
    },
    Pairs {
        count: u128,
        lost: u128,
        witnesses: Vec<Violation<'a>>,
    },
    UncertainPairs,
    BasisChanged,
    RemovedRule,
    AddedRule,
    Permission {
        direction: Direction<'a>,
        count: usize,
        sites: Option<super::SiteEvidence<'a>>,
    },
    Unused {
        direction: Direction<'a>,
    },
}

impl<'a> Review<'a> {
    fn record(&mut self, rule: &'a str, finding: Finding<'a>) {
        let status = match &finding {
            Finding::RemovedRule
            | Finding::BasisChanged
            | Finding::UncertainPairs
            | Finding::Permission { sites: None, .. } => Status::Indeterminate,
            Finding::Pairs { count: 0, .. } | Finding::Unused { .. } | Finding::AddedRule => {
                Status::NoObservedViolations
            }
            Finding::Placement { .. } | Finding::Pairs { .. } | Finding::Permission { .. } => {
                Status::Violation
            }
        };
        self.status = self.status.max(status);
        self.findings.push((rule, finding));
    }
}

fn unobserved<'a>(snapshot: &'a ReadSnapshot, policy: &Policy) -> BTreeSet<&'a str> {
    let mut paths: BTreeSet<_> = snapshot
        .gaps
        .iter()
        .filter(|(_, gap)| gap.unobserved_source())
        .filter_map(|(_, gap)| gap.file.as_deref())
        .filter(|path| policy.scope.contains(path))
        .collect();
    // A skip belongs to one scope. Another scope may have the document or explain its absence.
    if !paths.is_empty() {
        for (_, file) in &snapshot.files {
            paths.remove(file.path.as_str());
        }
        for (_, gap) in &snapshot.gaps {
            if let Some(path) = &gap.file
                && projection::document_missing(gap)
            {
                paths.remove(path.as_str());
            }
        }
    }
    paths
}

pub(in crate::structure) fn assess<'a>(
    report: &Report<'a>,
    policy: &'a Policy,
    snapshot: &'a ReadSnapshot,
    previous_snapshot: Option<&'a ReadSnapshot>,
    prior: Option<&'a Policy>,
    paths: BTreeSet<&'a str>,
) -> Review<'a> {
    let previous_files = previous_snapshot.map(|input| {
        input
            .files
            .iter()
            .map(|(_, file)| file.path.as_str())
            .collect::<BTreeSet<_>>()
    });
    let required = required_files(paths, policy, snapshot, report);
    let mut review = Review {
        status: required
            .values()
            .fold(report.status, |status, file| status.max(file.status())),
        unobserved: unobserved(snapshot, policy),
        previously_unobserved: previous_snapshot
            .map(|input| unobserved(input, policy))
            .unwrap_or_default(),
        required,
        findings: Vec::new(),
    };
    let mut previous: BTreeMap<_, _> = prior
        .into_iter()
        .flat_map(|p| &p.rules)
        .map(|rule| (rule.name.as_str(), rule))
        .collect();
    for row in &report.rules {
        let rule = policy
            .rules
            .iter()
            .find(|r| r.name == row.name)
            .expect("evaluated rule");
        for note in &row.coverage.notes {
            if let Some(file) = note.path
                && matches!(note.reason, "unassigned-file" | "overlapping-groups")
                && rule.group_by == GroupBy::Module
            {
                review.record(
                    row.name,
                    Finding::Placement {
                        reason: note.reason,
                        file,
                        in_previous: previous_files.as_ref().map(|files| files.contains(file)),
                    },
                );
            }
        }
        if let Some(comparison) = &row.comparison {
            review.record(row.name, pairs(row, comparison, policy, rule, snapshot));
        }
        if let Some(old) = prior {
            match previous.remove(row.name) {
                None => review.record(row.name, Finding::AddedRule),
                Some(before) if !same_basis(old, policy, before, rule) => {
                    review.record(row.name, Finding::BasisChanged);
                }
                Some(before) => permissions(&mut review, row, old, before, snapshot),
            }
        }
    }
    for name in previous.into_keys() {
        review.record(name, Finding::RemovedRule);
    }
    review
}

fn selectors(paths: &[String]) -> BTreeSet<&str> {
    paths.iter().map(String::as_str).collect()
}

fn same_basis(old: &Policy, new: &Policy, a: &Rule, b: &Rule) -> bool {
    let pattern = regex::Regex::as_str;
    a.kind == b.kind
        && a.group_by == b.group_by
        && a.reference_site() == b.reference_site()
        && a.target_placement == b.target_placement
        && a.exclude_tests == b.exclude_tests
        && a.test_entity_and_ancestors() == b.test_entity_and_ancestors()
        && a.test_site_pattern.as_ref().map(pattern) == b.test_site_pattern.as_ref().map(pattern)
        && a.test_attribute_pattern.as_ref().map(pattern)
            == b.test_attribute_pattern.as_ref().map(pattern)
        && a.non_increasing == b.non_increasing
        && a.relations.iter().all(|rel| b.relations.contains(rel))
        && b.relations.iter().all(|rel| a.relations.contains(rel))
        && selectors(&a.exclude_target_kinds) == selectors(&b.exclude_target_kinds)
        && selectors(&old.scope.include) == selectors(&new.scope.include)
        && old.scope.selected_builds_only == new.scope.selected_builds_only
        && selectors(&old.scope.exclude) == selectors(&new.scope.exclude)
        && (a.group_by == GroupBy::File
            || (old.modules.len() == new.modules.len()
                && old.modules.iter().all(|left| {
                    new.modules.iter().any(|right| {
                        left.name == right.name
                            && selectors(&left.paths) == selectors(&right.paths)
                            && (a.group_by != GroupBy::WorkspacePackage
                                || left.package == right.package)
                    })
                })))
}

fn permissions<'a>(
    review: &mut Review<'a>,
    row: &RuleReport<'a>,
    old: &'a Policy,
    before: &Rule,
    snapshot: &'a ReadSnapshot,
) {
    let mut prior_graph = None;
    let directions = &row.check.as_ref().expect("check report").directions;
    for observation in &directions.observed {
        let d = observation.direction;
        if observation.declared && !before.permits(d.from, d.to, d.scope == "test") {
            // The candidate's report omits sites for allowed edges. Reapply the prior
            // rule to these same facts, including its treatment of unknown test status.
            let sites = (observation.kind == "placed")
                .then(|| {
                    let graph = prior_graph.get_or_insert_with(|| {
                        projection::build(snapshot.into(), old, before, true, false)
                    });
                    let from = graph.nodes.binary_search(&d.from).ok()?;
                    let to = graph.nodes.binary_search(&d.to).ok()?;
                    let pair = (from, to);
                    let edge = graph.edges.get(&pair)?;
                    if graph.may_be_test(pair, before, d.scope == "test", None) {
                        return None;
                    }
                    Some(super::evidence(graph, edge, pair, d.scope).locations)
                })
                .flatten();
            review.record(
                row.name,
                Finding::Permission {
                    direction: d,
                    count: observation.count,
                    sites,
                },
            );
        }
    }
    for declared in &directions.declared {
        let mut d = declared.direction;
        if before.permits(d.from, d.to, d.scope == "test") {
            continue;
        }
        // A change from test-only to all makes only the production portion new.
        if before.permits(d.from, d.to, true) {
            d.scope = "production";
        }
        if !directions.observed.iter().any(|row| {
            row.direction.from == d.from
                && row.direction.to == d.to
                && (d.scope == "all" || d.scope == row.direction.scope)
        }) {
            let finding = if declared.evidence_held {
                Finding::Permission {
                    direction: d,
                    count: 0,
                    sites: None,
                }
            } else {
                Finding::Unused { direction: d }
            };
            review.record(row.name, finding);
        }
    }
}

// A component unchanged between snapshots cannot intersect an added component.
// Start with every pair in a replaced old component. Each pair in an intersection
// survives, so subtract it from both sides without enumerating quadratic pair lists.
fn pairs<'a>(
    row: &RuleReport<'a>,
    comparison: &Comparison<'a>,
    policy: &'a Policy,
    rule: &'a Rule,
    snapshot: &'a ReadSnapshot,
) -> Finding<'a> {
    if comparison.reason.is_some()
        || row
            .coverage
            .notes
            .iter()
            .chain(&row.coverage.previous)
            .any(|note| {
                note.held || (rule.group_by == GroupBy::Module && note.reason == "unassigned-file")
            })
    {
        return Finding::UncertainPairs;
    }
    let mut old = BTreeMap::new();
    let mut lost = 0_u128;
    for (index, component) in comparison.removed_components.iter().enumerate() {
        for (i, &name) in component.iter().enumerate() {
            lost += i as u128;
            old.insert(name, index);
        }
    }
    let mut count = 0_u128;
    let mut witnesses = Vec::new();
    let mut graph = None;
    for component in &comparison.added_components {
        let mut seen = BTreeMap::new();
        let mut added = 0;
        for (i, name) in component.iter().enumerate() {
            added += i as u128;
            if let Some(group) = old.get(name) {
                let overlap = seen.entry(group).or_insert(0_u128);
                added -= *overlap;
                lost -= *overlap;
                *overlap += 1;
            }
        }
        if added == 0 {
            continue;
        }
        count += added;
        // Check reports retain counts but no sites for cycles that passed the totals test.
        let graph = graph
            .get_or_insert_with(|| projection::build(snapshot.into(), policy, rule, true, false));
        let first = component
            .iter()
            .find_map(|name| {
                let from = graph.nodes.binary_search(name).ok()?;
                graph
                    .edges
                    .range((from, 0)..=(from, usize::MAX))
                    .find_map(|(&(src, to), _)| {
                        let target = graph.nodes[to];
                        let same = old.get(name).is_some_and(|id| Some(id) == old.get(target));
                        (!same && component.binary_search(&target).is_ok()).then_some((src, to))
                    })
            })
            .expect("a strongly connected component crosses every partition");
        witnesses.push(comparison::witness(
            graph,
            component,
            first,
            "new-mutual-pair",
        ));
    }
    Finding::Pairs {
        count,
        lost,
        witnesses,
    }
}
