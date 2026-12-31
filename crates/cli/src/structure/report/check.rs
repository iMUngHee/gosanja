use std::collections::BTreeSet;

use gosanja_schema::snapshot::Rel;
use serde::Serialize;

use super::super::evidence::Direction;
use super::super::policy::{GroupBy, Kind, Metric, Rule, Sites, TargetPlacement};
use super::super::projection::{Graph, Pair};

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::structure) struct RuleCheck<'a> {
    pub kind: Kind,
    pub(super) group_by: GroupBy,
    relations: &'a [Rel],
    reference_site: Sites,
    target_placement: TargetPlacement,
    exclude_target_kinds: &'a [String],
    exclude_tests: bool,
    test_entity_and_ancestors: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    test_attribute_pattern: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    test_site_pattern: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    test_file_paths: Option<Vec<&'a str>>,
    #[serde(skip)]
    excluded_tests: BTreeSet<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    non_increasing: Option<&'a [Metric]>,
    membership: Membership<'a>,
    pub directions: Directions<'a>,
}

#[derive(Debug, Serialize)]
struct Membership<'a> {
    basis: &'static str,
    groups: Vec<Group<'a>>,
}

#[derive(Debug, Serialize)]
struct Group<'a> {
    name: &'a str,
    files: BTreeSet<&'a str>,
}

#[derive(Debug, Serialize)]
pub(in crate::structure) struct Directions<'a> {
    pub declared: Vec<Declared<'a>>,
    pub observed: Vec<Observed<'a>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::structure) struct Declared<'a> {
    #[serde(flatten)]
    pub direction: Direction<'a>,
    pub count: usize,
    pub unresolved_count: usize,
    pub evidence_held: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::structure) struct Observed<'a> {
    #[serde(flatten)]
    pub direction: Direction<'a>,
    pub kind: &'static str,
    pub count: usize,
    pub declared: bool,
    pub evidence_held: bool,
}

impl<'a> RuleCheck<'a> {
    pub(super) fn excludes_test_file(&self, file: &str) -> bool {
        self.excluded_tests.contains(file)
    }

    /// The names of the groups, in order.
    pub fn groups(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.membership.groups.iter().map(|group| group.name)
    }

    pub(super) fn placed_files(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.membership
            .groups
            .iter()
            .flat_map(|group| group.files.iter().copied())
    }

    pub fn new(
        rule: &'a Rule,
        graph: &mut Graph<'a>,
        allowed: &[Direction<'a>],
        snapshot_paths: &BTreeSet<&'a str>,
    ) -> Self {
        let directions = Directions::new(graph, rule, allowed);
        let group_files = graph.package_files.take().unwrap_or_else(|| {
            let mut groups = vec![BTreeSet::new(); graph.nodes.len()];
            for (&file, ids) in &graph.files {
                for &id in ids {
                    groups[id].insert(file);
                }
            }
            groups
        });
        let membership = Membership {
            basis: match rule.group_by {
                GroupBy::File => "file",
                GroupBy::Module => "path-selector",
                GroupBy::WorkspacePackage => "compiler-package-witnesses",
            },
            groups: graph
                .nodes
                .iter()
                .copied()
                .zip(group_files)
                .map(|(name, files)| Group { name, files })
                .collect(),
        };
        let test_files: BTreeSet<_> = snapshot_paths
            .iter()
            .copied()
            .filter(|path| graph.is_test_file(path))
            .collect();
        Self {
            kind: rule.kind,
            group_by: rule.group_by,
            relations: &rule.relations,
            reference_site: rule.reference_site(),
            target_placement: rule.target_placement,
            exclude_target_kinds: &rule.exclude_target_kinds,
            exclude_tests: rule.exclude_tests,
            test_entity_and_ancestors: rule.test_entity_and_ancestors(),
            test_attribute_pattern: rule
                .test_attribute_pattern
                .as_ref()
                .map(regex::Regex::as_str),
            test_site_pattern: rule.test_site_pattern.as_ref().map(regex::Regex::as_str),
            test_file_paths: rule
                .test_site_pattern
                .as_ref()
                .map(|_| test_files.iter().copied().collect()),
            excluded_tests: if rule.exclude_tests {
                test_files
            } else {
                BTreeSet::new()
            },
            non_increasing: rule.non_increasing.as_deref(),
            membership,
            directions,
        }
    }
}

impl<'a> Directions<'a> {
    fn new(graph: &Graph<'a>, rule: &Rule, allowed: &[Direction<'a>]) -> Self {
        let external = |pair, test| {
            graph
                .workspace
                .as_ref()
                .map_or(0, |workspace| workspace.external_count(pair, test))
        };
        let declared = allowed
            .iter()
            .copied()
            .map(|direction| {
                let mut row = Declared {
                    direction,
                    count: 0,
                    unresolved_count: 0,
                    evidence_held: true,
                };
                if let (Ok(from), Ok(to)) = (
                    graph.nodes.binary_search(&direction.from),
                    graph.nodes.binary_search(&direction.to),
                ) {
                    let pair = (from, to);
                    let test_only = direction.scope == "test";
                    row.evidence_held = graph.evidence_held(pair);
                    if let Some(edge) = graph.edges.get(&pair) {
                        row.count = edge.counts.recorded
                            - if test_only { edge.counts.production } else { 0 };
                    }
                    row.unresolved_count =
                        external(pair, true) + if test_only { 0 } else { external(pair, false) };
                }
                row
            })
            .collect();

        let observation = |pair: Pair, test, kind, count| {
            let (from, to) = (graph.nodes[pair.0], graph.nodes[pair.1]);
            Observed {
                direction: Direction {
                    from,
                    to,
                    scope: if test { "test" } else { "production" },
                },
                kind,
                count,
                declared: rule.permits(from, to, test),
                evidence_held: graph.evidence_held(pair),
            }
        };
        let mut observed = Vec::new();
        for (&pair, edge) in &graph.edges {
            for (test, count) in [
                (false, edge.counts.production),
                (true, edge.counts.recorded - edge.counts.production),
            ] {
                if count != 0 {
                    observed.push(observation(pair, test, "placed", count));
                }
            }
        }
        if let Some(workspace) = &graph.workspace {
            observed.extend(
                workspace.external_counts().map(|(pair, test, count)| {
                    observation(pair, test, "unresolved-external", count)
                }),
            );
        }
        observed.sort_unstable_by_key(|row| {
            let direction = row.direction;
            (direction.from, direction.to, direction.scope, row.kind)
        });
        Self { declared, observed }
    }
}
