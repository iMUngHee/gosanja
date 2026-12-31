//! Groups of nodes that reach each other, a way around in one, and the rule that refuses them.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use gosanja_structure_graph::{LayoutEdge, order};

use super::directions::{held_directions, unobserved};
use super::{Held, Status, Totals, Violation, evidence};
use crate::structure::policy::Rule;
use crate::structure::projection::{Graph, Pair};

#[derive(Debug)]
pub(super) struct Cycles<'a> {
    pub totals: Totals,
    pub components: BTreeSet<Vec<&'a str>>,
}

pub(super) fn cycles<'a>(nodes: &[&'a str], pairs: impl IntoIterator<Item = Pair>) -> Cycles<'a> {
    let edges: Vec<_> = pairs
        .into_iter()
        .map(|(from, to)| LayoutEdge {
            from,
            to,
            layer_constraint: true,
            weight: None,
        })
        .collect();
    let positions = order(nodes, &edges, false);
    let mut by_component: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (&name, position) in nodes.iter().zip(&positions) {
        by_component
            .entry(position.component)
            .or_default()
            .push(name);
    }
    let nodes_in_cycles = by_component
        .values()
        .filter(|members| members.len() > 1)
        .map(Vec::len)
        .sum();
    let edges_in_cycles = edges
        .iter()
        .filter(|edge| positions[edge.from].component == positions[edge.to].component)
        .count();
    Cycles {
        totals: Totals {
            nodes_in_cycles,
            edges_in_cycles,
        },
        components: by_component
            .into_values()
            .filter(|members| members.len() > 1)
            .collect(),
    }
}

/// The groups of nodes that reach each other.
pub(in crate::structure) fn components<'a>(
    nodes: &[&'a str],
    pairs: impl IntoIterator<Item = Pair>,
) -> BTreeSet<Vec<&'a str>> {
    cycles(nodes, pairs).components
}

/// Judges a rule that refuses every cycle, or only the cycles that hold a chosen node.
pub(in crate::structure) fn refuse<'a>(
    graph: &Graph<'a>,
    rule: &Rule,
    chosen: Option<&BTreeSet<&str>>,
) -> (Status, Held<'a>, Vec<Violation<'a>>) {
    let concerned = |mut cycles: BTreeSet<Vec<&'a str>>| {
        if let Some(names) = chosen {
            cycles.retain(|members| members.iter().any(|name| names.contains(name)));
        }
        cycles
    };
    let cycles = concerned(components(&graph.nodes, graph.edges.keys().copied()));
    let possible = concerned(possible(graph));
    let status = if !cycles.is_empty() {
        Status::Violation
    } else if !possible.is_empty() || unobserved(graph) {
        Status::Indeterminate
    } else {
        Status::NoObservedViolations
    };
    let held = if possible == cycles {
        Held::default()
    } else {
        // One that no chosen node is an end of can still close a cycle around it.
        held_directions(graph, rule, None, &[])
    };
    let violations = cycles
        .into_iter()
        .map(|members| Violation {
            members: members.clone(),
            ..witness(graph, &members, shortcut(graph, &members), "cycle")
        })
        .collect();
    (status, held, violations)
}

/// The groups of nodes that would reach each other if every direction in doubt were there.
fn possible<'a>(graph: &Graph<'a>) -> BTreeSet<Vec<&'a str>> {
    let impact = &graph.impact;
    if impact.scope_unavailable || !impact.incident.is_empty() {
        // Each node can use one that can use each node.
        let all = (graph.nodes.len() > 1).then(|| graph.nodes.clone());
        return all.into_iter().collect();
    }
    let mut pairs: Vec<_> = graph.edges.keys().chain(&impact.pairs).copied().collect();
    if let Some(&open) = impact.outgoing.first() {
        // An open node can use every node, so it is in a cycle with each one that leads to it.
        let mut users: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &(from, to) in &pairs {
            users.entry(to).or_default().push(from);
        }
        let mut leading = impact.outgoing.clone();
        let mut pending: Vec<_> = leading.iter().copied().collect();
        while let Some(node) = pending.pop() {
            let users = users.get(&node).into_iter().flatten();
            pending.extend(users.filter(|&&user| leading.insert(user)));
        }
        pairs.extend(impact.outgoing.iter().map(|&other| (other, open)));
        pairs.extend(leading.into_iter().map(|node| (open, node)));
        pairs.retain(|(from, to)| from != to);
    }
    components(&graph.nodes, pairs)
}

/// A direction of the component that another one answers, or else its first direction.
fn shortcut(graph: &Graph<'_>, component: &[&str]) -> Pair {
    let member = |id: usize| component.binary_search(&graph.nodes[id]).is_ok();
    let inside = || {
        let pairs = graph.edges.keys().copied();
        pairs.filter(|&(from, to)| member(from) && member(to))
    };
    inside()
        .find(|&(from, to)| graph.edges.contains_key(&(to, from)))
        .or_else(|| inside().next())
        .expect("a component of several nodes has directions")
}

pub(super) fn witness<'a>(
    graph: &Graph<'a>,
    component: &[&str],
    first: Pair,
    kind: &'static str,
) -> Violation<'a> {
    let member = |id: usize| component.binary_search(&graph.nodes[id]).is_ok();
    let mut path = vec![first];
    let mut visited = BTreeMap::from([(first.1, first.1)]);
    let mut pending = VecDeque::from([first.1]);
    while let Some(from) = pending.pop_front() {
        if from == first.0 {
            let mut vertex = from;
            let mut back = Vec::new();
            while vertex != first.1 {
                let parent = visited[&vertex];
                back.push((parent, vertex));
                vertex = parent;
            }
            path.extend(back.into_iter().rev());
            break;
        }
        for (&(_, to), _) in graph.edges.range((from, 0)..=(from, usize::MAX)) {
            if member(to)
                && let std::collections::btree_map::Entry::Vacant(entry) = visited.entry(to)
            {
                entry.insert(from);
                pending.push_back(to);
            }
        }
    }
    let cycle = path
        .iter()
        .take(12)
        .map(|&pair| evidence(graph, &graph.edges[&pair], pair, "all"))
        .collect();
    Violation {
        kind,
        members: Vec::new(),
        evidence: evidence(graph, &graph.edges[&first], first, "all"),
        cycle,
        remaining_cycle_edges: path.len().saturating_sub(12),
    }
}
