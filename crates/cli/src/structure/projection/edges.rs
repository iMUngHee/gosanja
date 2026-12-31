use std::collections::{BTreeMap, BTreeSet};

use gosanja_core::validate::ReadSnapshot;
use gosanja_schema::position::Site;
use gosanja_schema::snapshot::RelationRow;
use gosanja_structure_graph::{Reference, SiteBasis, project};

use super::entities::{EntityIndex, target_groups};
use super::{Graph, Impact};
use crate::structure::evidence::Notice;
use crate::structure::policy::{GroupBy, Policy, Rule, TargetPlacement};

pub(super) fn selected_sites<'a>(
    rule: &Rule,
    relation: &'a RelationRow,
) -> impl Iterator<Item = &'a Site> + use<'a> {
    let limit = match SiteBasis::from(rule.reference_site()) {
        SiteBasis::First => 1,
        SiteBasis::All => usize::MAX,
    };
    relation.sites.iter().flatten().take(limit)
}

type SiteNotices<'a> = BTreeMap<(&'a str, &'a str, BTreeSet<usize>), (u64, u64)>;

fn record_notice<'a>(
    notices: &mut SiteNotices<'a>,
    reason: &'a str,
    site: &'a Site,
    groups: BTreeSet<usize>,
) {
    let line = u64::from(site.range().start().0) + 1;
    let (first, count) = notices
        .entry((reason, site.file(), groups))
        .or_insert((line, 0));
    *first = (*first).min(line);
    *count += 1;
}

pub(super) fn add_edges<'a>(
    graph: &mut Graph<'a>,
    snapshot: &'a ReadSnapshot,
    policy: &Policy,
    rule: &Rule,
    index: &EntityIndex<'a>,
) {
    let mut notices = BTreeMap::new();
    let mut discarded = BTreeSet::new();
    let mut references: BTreeMap<Option<usize>, Vec<Reference<'a>>> = BTreeMap::new();
    for (_, relation) in &snapshot.relations {
        if !rule.relations.contains(&relation.rel) {
            continue;
        }
        let Some(&target) = index.entities.get(relation.to.as_str()).filter(|target| {
            target
                .kind
                .as_ref()
                .is_none_or(|kind| !rule.exclude_target_kinds.contains(kind))
        }) else {
            continue;
        };
        let endpoint_test = graph.tests.entity(&relation.from) || graph.tests.entity(&relation.to);
        if rule.exclude_tests && endpoint_test {
            continue;
        }
        let package_source = index
            .packages_by_entity
            .get(relation.from.as_str())
            .copied();
        let Some(targets) = target_groups(graph, policy, rule, target, index) else {
            continue;
        };
        for site in selected_sites(rule, relation) {
            let file = site.file();
            if !policy.scope.contains(file) || rule.exclude_tests && graph.tests.file(file) {
                continue;
            }
            let matches = &graph.files[file];
            if matches.is_empty() && package_source.is_none() {
                continue;
            }
            if rule.target_placement == TargetPlacement::DirectDefinition && target.def.is_none() {
                if discarded.insert((file, target.key.as_str())) {
                    record_notice(
                        &mut notices,
                        "no-direct-definition",
                        site,
                        matches.iter().copied().collect(),
                    );
                }
                continue;
            }
            let source = if rule.group_by == GroupBy::WorkspacePackage {
                package_source
            } else {
                matches.first().copied().filter(|_| matches.len() == 1)
            };
            let (Some(from), [to]) = (source, targets.as_slice()) else {
                let candidates = source
                    .as_ref()
                    .map_or(matches.as_slice(), std::slice::from_ref);
                let groups = unavailable_edge(&mut graph.impact, candidates, &targets);
                record_notice(
                    &mut notices,
                    "reference-placement-unavailable",
                    site,
                    groups,
                );
                continue;
            };
            let pair = (from, *to);
            let test = endpoint_test || graph.tests.file(file);
            if graph.may_be_test(pair, rule, test, Some((relation, file))) {
                graph.impact.pairs.insert(pair);
                record_notice(
                    &mut notices,
                    "test-classification-unavailable",
                    site,
                    BTreeSet::from([from, *to]),
                );
                continue;
            }
            references
                .entry(package_source)
                .or_default()
                .push(Reference {
                    target_module: Some(*to),
                    target_kind: target.kind.as_deref(),
                    sites: std::slice::from_ref(site),
                    endpoint_is_test: endpoint_test,
                });
        }
    }
    project_edges(graph, rule, references, notices);
}

fn unavailable_edge(impact: &mut Impact, sources: &[usize], targets: &[usize]) -> BTreeSet<usize> {
    if targets.is_empty() {
        impact.outgoing.extend(sources);
    } else {
        for &from in sources {
            impact.pairs.extend(
                targets
                    .iter()
                    .filter(|&&to| to != from)
                    .map(|&to| (from, to)),
            );
        }
    }
    sources.iter().chain(targets).copied().collect()
}

fn project_edges<'a>(
    graph: &mut Graph<'a>,
    rule: &Rule,
    references: BTreeMap<Option<usize>, Vec<Reference<'a>>>,
    notices: SiteNotices<'a>,
) {
    for ((reason, path, groups), (line, occurrences)) in notices {
        graph.notices.push(Notice {
            reason,
            scope_id: graph.file_owners.get(path).copied(),
            path: Some(path),
            line: (rule.group_by == GroupBy::WorkspacePackage).then_some(line),
            gap: None,
            layer: None,
            code: None,
            occurrences: Some(occurrences),
            groups: groups.into_iter().map(|id| graph.nodes[id]).collect(),
            held: reason != "no-direct-definition",
            record: None,
        });
    }
    for (package_source, references) in references {
        let projection = project(references, SiteBasis::All, &[], true, |site| {
            let source =
                package_source.or_else(|| match graph.files.get(site.file()).map(Vec::as_slice) {
                    Some([id]) => Some(*id),
                    _ => None,
                });
            (source, graph.tests.file(site.file()))
        });
        graph.edges.extend(
            projection
                .edges
                .into_iter()
                .filter(|((from, to), _)| from != to),
        );
    }
}
