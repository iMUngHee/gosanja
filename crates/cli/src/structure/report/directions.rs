use std::collections::BTreeSet;

use super::{Held, IncomingDirection, RuleGuidance, SiteEvidence, Status, Violation, evidence};
use crate::structure::evidence::Direction;
use crate::structure::policy::{AllowScope, Kind, Rule};
use crate::structure::projection::Graph;

pub(in crate::structure) fn allowed(rule: &Rule) -> Vec<Direction<'_>> {
    let mut result: Vec<_> = rule
        .allowed
        .iter()
        .flatten()
        .map(|allow| Direction {
            from: &allow.from,
            to: &allow.to,
            scope: if allow.scope == Some(AllowScope::Test) {
                "test"
            } else {
                "all"
            },
        })
        .collect();
    result.sort_unstable_by_key(|edge| (edge.from, edge.to, edge.scope));
    result
}

pub(in crate::structure) fn incoming<'a>(
    graph: &Graph<'a>,
    rule: &Rule,
    chosen: &BTreeSet<&str>,
) -> RuleGuidance<'a> {
    const LIMIT: usize = 20;
    let mut incoming = Vec::new();
    let mut remaining_incoming = 0;
    for (&(from, to), edge) in &graph.edges {
        if chosen.contains(graph.nodes[to]) && !chosen.contains(graph.nodes[from]) {
            if incoming.len() < LIMIT {
                incoming.push(IncomingDirection {
                    from: graph.nodes[from],
                    to: graph.nodes[to],
                    locations: SiteEvidence::new(edge.sites.iter().map(|site| site.site)),
                });
            } else {
                remaining_incoming += 1;
            }
        }
    }
    RuleGuidance {
        group_by: rule.group_by,
        reference_site: rule.reference_site(),
        incoming,
        remaining_incoming,
    }
}

pub(in crate::structure) fn directions<'a>(
    graph: &Graph<'a>,
    rule: &Rule,
    chosen: Option<&BTreeSet<&str>>,
    allowed: &[Direction<'a>],
) -> (Status, Held<'a>, Vec<Violation<'a>>) {
    let held = held_directions(graph, rule, chosen, allowed);
    let mut violations = Vec::new();
    for (&pair @ (from, to), edge) in &graph.edges {
        if chosen.is_some_and(|names| {
            !names.contains(graph.nodes[from]) && !names.contains(graph.nodes[to])
        }) {
            continue;
        }
        for (scope, count, test) in [
            ("production", edge.counts.production, false),
            ("test", edge.counts.recorded - edge.counts.production, true),
        ] {
            if count > 0 && !rule.permits(graph.nodes[from], graph.nodes[to], test) {
                violations.push(Violation {
                    kind: "forbidden-dependency",
                    members: Vec::new(),
                    evidence: evidence(graph, edge, pair, scope),
                    cycle: Vec::new(),
                    remaining_cycle_edges: 0,
                });
            }
        }
    }
    let status = if !violations.is_empty() {
        Status::Violation
    } else if held.count != 0 || unobserved(graph) {
        Status::Indeterminate
    } else {
        Status::NoObservedViolations
    };
    (status, held, violations)
}

/// Whether the snapshot holds too little for any direction, held ones included.
pub(super) fn unobserved(graph: &Graph<'_>) -> bool {
    graph.impact.scope_unavailable && (graph.nodes.len() < 2 || graph.files.is_empty())
}

pub(super) fn held_directions<'a>(
    graph: &Graph<'a>,
    rule: &Rule,
    chosen: Option<&BTreeSet<&str>>,
    allowed: &[Direction<'a>],
) -> Held<'a> {
    let impact = &graph.impact;
    let broad_count = |without: Option<&BTreeSet<&str>>| {
        let (mut nodes, mut from, mut to) = (0_u64, 0, 0);
        for (id, name) in graph.nodes.iter().enumerate() {
            if without.is_some_and(|names| names.contains(name)) {
                continue;
            }
            nodes += 1;
            let incident = impact.scope_unavailable || impact.incident.contains(&id);
            from += u64::from(incident || impact.outgoing.contains(&id));
            to += u64::from(incident);
        }
        // Every incident column already has its self-pair excluded in an affected row.
        from * nodes.saturating_sub(1) + (nodes - from) * to
    };
    let mut count = broad_count(None);
    if chosen.is_some() {
        count -= broad_count(chosen);
    }
    let mut except = Vec::new();
    let mut test_permitted = Vec::new();
    for &direction in allowed {
        let (Ok(from), Ok(to)) = (
            graph.nodes.binary_search(&direction.from),
            graph.nodes.binary_search(&direction.to),
        ) else {
            continue;
        };
        if from == to
            || chosen.is_some_and(|names| !direction.includes(names))
            || !impact.broad((from, to))
        {
            continue;
        }
        if direction.scope == "all" {
            except.push(direction);
            count -= 1;
        } else if !rule.exclude_tests && !rule.permits(direction.from, direction.to, false) {
            test_permitted.push(direction);
        }
    }
    // More references in a direction that is already there change no cycle.
    let settled = |pair| rule.kind == Kind::NoCycles && graph.edges.contains_key(&pair);
    let mut pairs = Vec::new();
    for &(from, to) in &impact.pairs {
        let (from_name, to_name) = (graph.nodes[from], graph.nodes[to]);
        if !impact.broad((from, to))
            && !settled((from, to))
            && chosen.is_none_or(|names| names.contains(from_name) || names.contains(to_name))
            && !rule.permits(from_name, to_name, false)
        {
            pairs.push(Direction {
                from: from_name,
                to: to_name,
                scope: if rule.exclude_tests || rule.permits(from_name, to_name, true) {
                    "production"
                } else {
                    "all"
                },
            });
        }
    }
    let names = |ids: &BTreeSet<usize>| ids.iter().map(|&id| graph.nodes[id]).collect();
    Held {
        count: count + pairs.len() as u64,
        scope: impact.scope_unavailable,
        only_production: rule.exclude_tests,
        incident: names(&impact.incident),
        outgoing: names(&impact.outgoing),
        pairs,
        touching: graph
            .nodes
            .iter()
            .copied()
            .filter(|name| chosen.is_some_and(|names| names.contains(name)))
            .collect(),
        except,
        test_permitted,
    }
}
