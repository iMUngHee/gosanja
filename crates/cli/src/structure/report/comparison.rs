use std::collections::BTreeSet;

use gosanja_schema::snapshot::Layer;

use super::cyclic::{Cycles, cycles, witness};
use super::{Comparison, Status, Totals, Violation};
use crate::structure::policy::{Metric, Rule};
use crate::structure::projection::{Graph, layer_present};

impl Totals {
    fn metric(self, metric: Metric) -> usize {
        match metric {
            Metric::NodesInCycles => self.nodes_in_cycles,
            Metric::EdgesInCycles => self.edges_in_cycles,
        }
    }
}

fn upper(graph: &Graph<'_>, observed: Totals) -> Totals {
    if graph.impact.scope_unavailable {
        return Totals {
            nodes_in_cycles: usize::MAX,
            edges_in_cycles: usize::MAX,
        };
    }
    if !graph.impact.incident.is_empty() || !graph.impact.outgoing.is_empty() {
        let nodes = graph.nodes.len();
        return Totals {
            nodes_in_cycles: nodes,
            edges_in_cycles: nodes.saturating_mul(nodes.saturating_sub(1)),
        };
    }
    if graph.impact.pairs.is_empty() {
        return observed;
    }
    let pairs: BTreeSet<_> = graph
        .edges
        .keys()
        .chain(&graph.impact.pairs)
        .copied()
        .collect();
    cycles(&graph.nodes, pairs).totals
}

fn comparable(current: &Graph<'_>, previous: &Graph<'_>, rule: &Rule, tool_matches: bool) -> bool {
    let matched_scopes = |a: &Graph<'_>, b: &Graph<'_>| {
        a.scopes.iter().all(|left| {
            b.scopes.iter().any(|right| {
                left.path == right.path
                    && left.adapter == right.adapter
                    && left.indexers == right.indexers
                    && [Layer::Base]
                        .iter()
                        .chain(rule.test_layers())
                        .all(|&layer| layer_present(left, layer) && layer_present(right, layer))
            })
        })
    };
    tool_matches
        && !current.scopes.is_empty()
        && current.scopes.len() == previous.scopes.len()
        && matched_scopes(current, previous)
        && matched_scopes(previous, current)
}

pub(in crate::structure) fn compare<'a>(
    graph: &Graph<'a>,
    previous: Option<&Graph<'a>>,
    rule: &Rule,
    tool_matches: bool,
) -> (Status, Comparison<'a>, Vec<Violation<'a>>) {
    let new = cycles(&graph.nodes, graph.edges.keys().copied());
    let mut comparison = Comparison {
        current: new.totals,
        previous: None,
        added_components: Vec::new(),
        removed_components: Vec::new(),
        observed: None,
        reason: None,
    };
    let Some(previous) = previous else {
        comparison.reason = Some("previous snapshot required");
        return (Status::Indeterminate, comparison, Vec::new());
    };
    let old = cycles(&previous.nodes, previous.edges.keys().copied());
    comparison.previous = Some(old.totals);
    comparison.added_components = new
        .components
        .difference(&old.components)
        .cloned()
        .collect();
    comparison.removed_components = old
        .components
        .difference(&new.components)
        .cloned()
        .collect();
    let metrics = rule
        .non_increasing
        .as_deref()
        .expect("cycle rule has comparison metrics");
    let greater = |a: Totals, b: Totals| {
        metrics
            .iter()
            .map(|&metric| a.metric(metric))
            .gt(metrics.iter().map(|&metric| b.metric(metric)))
    };
    comparison.observed = Some(if greater(new.totals, old.totals) {
        Status::Violation
    } else {
        Status::NoObservedViolations
    });
    let status = if !comparable(graph, previous, rule, tool_matches) {
        comparison.reason = Some("snapshot scopes, required layers or tooling cannot be compared");
        Status::Indeterminate
    } else if greater(new.totals, upper(previous, old.totals)) {
        Status::Violation
    } else if !greater(upper(graph, new.totals), old.totals) {
        Status::NoObservedViolations
    } else {
        comparison.reason = Some("missing observations could change the cycle comparison");
        Status::Indeterminate
    };
    let violations = if status == Status::Violation {
        cycle_evidence(graph, previous, &new)
    } else {
        Vec::new()
    };
    (status, comparison, violations)
}

fn cycle_evidence<'a>(
    graph: &Graph<'a>,
    previous: &Graph<'_>,
    cycles: &Cycles<'a>,
) -> Vec<Violation<'a>> {
    let mut violations = Vec::new();
    let old: BTreeSet<_> = previous
        .edges
        .keys()
        .map(|&(from, to)| (previous.nodes[from], previous.nodes[to]))
        .collect();
    for component in &cycles.components {
        let member = |id: usize| component.binary_search(&graph.nodes[id]).is_ok();
        let mut pairs = graph
            .edges
            .keys()
            .copied()
            .filter(|&(from, to)| member(from) && member(to));
        let Some(first) =
            pairs.find(|&(from, to)| !old.contains(&(graph.nodes[from], graph.nodes[to])))
        else {
            continue;
        };
        violations.push(witness(graph, component, first, "cycle-regression"));
    }
    violations
}
