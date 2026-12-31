use std::collections::{BTreeMap, BTreeSet};

use gosanja_core::identity::{Parsed, parse};
use gosanja_core::validate::ReadSnapshot;
use gosanja_schema::snapshot::GapKind;
use serde::Serialize;

use super::edges::selected_sites;
use super::entities::{EntityIndex, package_key};
use super::{Graph, Pair};
use crate::structure::evidence::{Direction, Location, Notice};
use crate::structure::policy::{Policy, Rule, TargetPlacement};

#[derive(Debug)]
pub(in crate::structure) struct Observations<'a> {
    external: BTreeMap<(Pair, bool), (usize, Location<'a>)>,
    missing_sites: BTreeSet<Pair>,
    undeclared: Vec<UndeclaredPackage<'a>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::structure) struct Report<'a> {
    internal: Vec<DirectionCount<'a>>,
    unresolved_external: Vec<DirectionCount<'a>>,
    undeclared_packages: Vec<UndeclaredPackage<'a>>,
    holds: Vec<Hold<'a>>,
}

#[derive(Debug, Serialize)]
struct DirectionCount<'a> {
    #[serde(flatten)]
    direction: Direction<'a>,
    count: usize,
    site: Location<'a>,
    forbidden: bool,
}

#[derive(Debug, Serialize)]
struct UndeclaredPackage<'a> {
    manager: String,
    name: String,
    site: Location<'a>,
}

#[derive(Debug, Serialize)]
struct Hold<'a> {
    reason: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    record: Option<Location<'static>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gap: Option<GapKind>,
}

impl<'a> Observations<'a> {
    pub(super) fn collect(
        graph: &mut Graph<'a>,
        snapshot: &'a ReadSnapshot,
        policy: &Policy,
        rule: &Rule,
        index: &EntityIndex<'a>,
    ) -> Self {
        let targets: BTreeMap<_, _> = snapshot
            .externals
            .iter()
            .filter(|_| rule.target_placement != TargetPlacement::DirectDefinition)
            .filter_map(|(_, row)| {
                let package = index
                    .packages
                    .get(&package_key(&row.package.manager, &row.package.name))?;
                Some((row.key.as_str(), *package))
            })
            .collect();
        let mut external = BTreeMap::new();
        let mut missing_sites = BTreeSet::new();
        for (row, relation) in &snapshot.relations {
            if !rule.relations.contains(&relation.rel) {
                continue;
            }
            let Some(&from) = index.packages_by_entity.get(relation.from.as_str()) else {
                continue;
            };
            let key = relation.to.as_str();
            let endpoint_test = graph.tests.entity(&relation.from) || graph.tests.entity(key);
            if rule.exclude_tests && endpoint_test {
                continue;
            }
            if relation.sites.as_deref().unwrap_or_default().is_empty() {
                if let Some(&to) = targets
                    .get(key)
                    .or_else(|| index.packages_by_entity.get(key))
                    && from != to
                {
                    missing_sites.insert((from, to));
                    graph.notice(
                        "reference-site-unavailable",
                        None,
                        &[from, to],
                        Some(("relations.jsonl", *row)),
                    );
                }
                continue;
            }
            let Some(&to) = targets.get(key).filter(|&&to| from != to) else {
                continue;
            };
            for site in
                selected_sites(rule, relation).filter(|site| policy.scope.contains(site.file()))
            {
                let test = endpoint_test || graph.tests.file(site.file());
                if rule.exclude_tests && test {
                    continue;
                }
                let location = Location::from(site);
                if graph.may_be_test((from, to), rule, test, Some((relation, site.file()))) {
                    graph.hold_test_classification((from, to), location);
                    continue;
                }
                let (count, first) = external.entry(((from, to), test)).or_insert((0, location));
                *count += 1;
                *first = (*first).min(location);
            }
        }
        let mut packages: BTreeMap<_, Location<'_>> = BTreeMap::new();
        for (_, entity) in &snapshot.entities {
            if index.packages_by_entity.contains_key(entity.key.as_str()) {
                continue;
            }
            let Some(Parsed::Global(symbol)) =
                entity.symbol.as_deref().and_then(|raw| parse(raw).ok())
            else {
                continue;
            };
            let location = entity
                .sites()
                .filter(|site| policy.scope.contains(&site.file))
                .map(|site| Location::source(&site.file, site.name.start().0))
                .min();
            if let Some(location) = location {
                let first = packages
                    .entry((symbol.manager, symbol.package))
                    .or_insert(location);
                *first = (*first).min(location);
            }
        }
        Self {
            external,
            missing_sites,
            undeclared: packages
                .into_iter()
                .map(|((manager, name), site)| UndeclaredPackage {
                    manager,
                    name,
                    site,
                })
                .collect(),
        }
    }

    pub(super) fn has_missing_site(&self, pair: Pair) -> bool {
        self.missing_sites.contains(&pair)
    }

    /// Doubts the directions with a reference that has no place among the edges, and says which
    /// reference for those without an edge. A relation without a site already has a notice.
    pub(super) fn hold_unplaced(&self, graph: &mut Graph<'a>) {
        graph.impact.pairs.extend(self.unplaced());
        let mut references: BTreeMap<Pair, (usize, Location<'a>)> = BTreeMap::new();
        for (&(pair, _), &(count, site)) in &self.external {
            if graph.edges.contains_key(&pair) {
                continue;
            }
            let (total, first) = references.entry(pair).or_insert((0, site));
            *total += count;
            *first = (*first).min(site);
        }
        for ((from, to), (count, site)) in references {
            graph.notices.push(Notice {
                reason: "unresolved-external-reference",
                scope_id: graph.file_owners.get(site.file).copied(),
                path: Some(site.file),
                line: Some(site.line),
                gap: None,
                layer: None,
                code: None,
                occurrences: Some(count as u64),
                groups: vec![graph.nodes[from], graph.nodes[to]],
                held: true,
                record: None,
            });
        }
    }

    /// The directions with a reference that has no place among the edges.
    pub(in crate::structure) fn unplaced(&self) -> impl Iterator<Item = Pair> {
        let external = self.external.keys().map(|&(pair, _)| pair);
        external.chain(self.missing_sites.iter().copied())
    }

    pub(in crate::structure) fn external_count(&self, pair: Pair, test: bool) -> usize {
        self.external
            .get(&(pair, test))
            .map_or(0, |&(count, _)| count)
    }

    pub(in crate::structure) fn external_counts(
        &self,
    ) -> impl Iterator<Item = (Pair, bool, usize)> {
        self.external
            .iter()
            .map(|(&(pair, test), &(count, _))| (pair, test, count))
    }

    pub(in crate::structure) fn report(
        self,
        graph: &Graph<'a>,
        rule: &Rule,
        chosen: Option<&BTreeSet<&str>>,
        coverage_held: bool,
    ) -> Report<'a> {
        let direction = |(from, to): Pair, test, count, site| DirectionCount {
            direction: Direction {
                from: graph.nodes[from],
                to: graph.nodes[to],
                scope: if test { "test" } else { "production" },
            },
            count,
            site,
            forbidden: !rule.permits(graph.nodes[from], graph.nodes[to], test),
        };
        let relevant =
            |row: &DirectionCount<'a>| chosen.is_none_or(|names| row.direction.includes(names));
        let internal = graph
            .edges
            .iter()
            .flat_map(|(&pair, edge)| {
                [false, true].into_iter().filter_map(move |test| {
                    let site = edge.sites.iter().find(|site| site.test == test)?.site;
                    let count = if test {
                        edge.counts.recorded - edge.counts.production
                    } else {
                        edge.counts.production
                    };
                    Some(direction(pair, test, count, Location::from(site)))
                })
            })
            .filter(&relevant)
            .collect();
        let unresolved_external = self
            .external
            .into_iter()
            .map(|((pair, test), (count, site))| direction(pair, test, count, site))
            .filter(relevant)
            .collect();
        let holds = graph
            .notices
            .iter()
            .filter(|note| {
                (coverage_held || note.reason == "reference-site-unavailable")
                    && note.held
                    && chosen.is_none_or(|names| {
                        note.groups.is_empty()
                            || note.groups.iter().any(|name| names.contains(name))
                    })
            })
            .map(|note| Hold {
                reason: note.reason,
                path: note.path,
                line: note.line,
                record: note
                    .record
                    .filter(|_| note.line.is_none())
                    .map(|(file, line)| Location {
                        file,
                        line: line as u64,
                    }),
                gap: note.gap,
            })
            .collect();
        Report {
            internal,
            unresolved_external,
            undeclared_packages: self.undeclared,
            holds,
        }
    }
}
