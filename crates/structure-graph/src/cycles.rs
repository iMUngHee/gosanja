use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use crate::layout::components;

/// An edge without which a cycle falls apart, when nothing takes its place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Split {
    pub edge: (usize, usize),
    /// The groups of at least 2 vertices that still reach each other, the largest first. A vertex
    /// in none of them is out of every cycle.
    pub rest: Vec<Vec<usize>>,
}

impl Split {
    /// How many pairs of vertices still reach each other.
    #[must_use]
    pub fn pairs(&self) -> usize {
        let pairs = |group: &Vec<usize>| group.len() * (group.len() - 1) / 2;
        self.rest.iter().map(pairs).sum()
    }
}

/// The edges that each split a cycle when it alone is removed, in ascending order.
///
/// Supply the edges between vertices that all reach each other, as the members of one component
/// of [`order`](crate::order) do.
#[must_use]
pub fn splits(edges: impl IntoIterator<Item = (usize, usize)>) -> Vec<Split> {
    let edges: BTreeSet<_> = edges.into_iter().collect();
    let vertices: BTreeSet<_> = edges.iter().flat_map(|&(from, to)| [from, to]).collect();
    let vertices: Vec<_> = vertices.into_iter().collect();
    let at = |vertex| vertices.partition_point(|&other| other < vertex);
    let mut graph = vec![BTreeSet::new(); vertices.len()];
    let mut reverse = graph.clone();
    for &(from, to) in &edges {
        graph[at(from)].insert(at(to));
        reverse[at(to)].insert(at(from));
    }
    // One tree leads from a vertex to all others and one leads from them to it. Together they
    // keep the cycle whole, so no other edge can split it.
    let mut candidates = tree(&graph);
    candidates.extend(tree(&reverse).into_iter().map(|(to, from)| (from, to)));
    candidates
        .into_iter()
        .filter_map(|(from, to)| {
            graph[from].remove(&to);
            let rest = (!leads(&graph, from, to)).then(|| groups(&graph));
            graph[from].insert(to);
            let named = |group: Vec<usize>| group.into_iter().map(|id| vertices[id]).collect();
            Some(Split {
                edge: (vertices[from], vertices[to]),
                rest: rest?.into_iter().map(named).collect(),
            })
        })
        .collect()
}

/// The edges by which a search from the first vertex finds the others.
fn tree(graph: &[BTreeSet<usize>]) -> BTreeSet<(usize, usize)> {
    let mut found = vec![false; graph.len()];
    let mut edges = BTreeSet::new();
    let mut pending: Vec<_> = (0..graph.len().min(1)).collect();
    found[..pending.len()].fill(true);
    while let Some(from) = pending.pop() {
        for &to in &graph[from] {
            if !std::mem::replace(&mut found[to], true) {
                edges.insert((from, to));
                pending.push(to);
            }
        }
    }
    edges
}

fn leads(graph: &[BTreeSet<usize>], from: usize, to: usize) -> bool {
    let mut found = vec![false; graph.len()];
    found[from] = true;
    let mut pending = vec![from];
    while let Some(vertex) = pending.pop() {
        for &next in &graph[vertex] {
            if next == to {
                return true;
            }
            if !std::mem::replace(&mut found[next], true) {
                pending.push(next);
            }
        }
    }
    false
}

fn groups(graph: &[BTreeSet<usize>]) -> Vec<Vec<usize>> {
    let mut groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (vertex, component) in components(graph).into_iter().enumerate() {
        groups.entry(component).or_default().push(vertex);
    }
    let mut groups: Vec<_> = groups
        .into_values()
        .filter(|group| group.len() > 1)
        .collect();
    groups.sort_unstable_by_key(|group| (Reverse(group.len()), group[0]));
    groups
}
