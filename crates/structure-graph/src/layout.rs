use std::collections::{BTreeMap, BTreeSet};

/// A directed edge over indexes into the module list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayoutEdge {
    pub from: usize,
    pub to: usize,
    /// Whether the edge participates in SCC discovery and layer placement.
    pub layer_constraint: bool,
    /// Its weight for ordering nodes within a layer. `None` leaves the edge out of this pass.
    pub weight: Option<u32>,
}

/// Component, layer and position of a module in the selected graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeOrder {
    /// When ranking clusters, this identifies the component containing the module's cluster.
    pub component: usize,
    pub layer: usize,
    pub ordinal: usize,
}

/// Orders modules with the same input indexes used by the edges.
///
/// Supply module clusters in canonical module order for stable module IDs and tie breaks.
/// With `rank_clusters`, each cluster is one vertex for SCC discovery and layering. Within
/// each layer the layout keeps clusters together and uses edge weights to order their modules.
///
/// # Panics
///
/// Panics if an edge endpoint is outside the module list.
#[must_use]
pub fn order(clusters: &[&str], edges: &[LayoutEdge], rank_clusters: bool) -> Vec<NodeOrder> {
    let mut indices = BTreeMap::new();
    let representative: Vec<_> = clusters
        .iter()
        .enumerate()
        .map(|(i, cluster)| {
            let next = indices.len();
            if rank_clusters {
                *indices.entry(*cluster).or_insert(next)
            } else {
                i
            }
        })
        .collect();
    let count = if rank_clusters {
        indices.len()
    } else {
        clusters.len()
    };
    let mut graph = vec![BTreeSet::new(); count];
    for edge in edges {
        let (Some(&from), Some(&to)) = (representative.get(edge.from), representative.get(edge.to))
        else {
            panic!("layout edge refers to a module outside the module list");
        };
        if edge.layer_constraint && from != to {
            graph[from].insert(to);
        }
    }
    let (components, layers) = levels(&graph);
    let mut layer_order = BTreeMap::<usize, Vec<usize>>::new();
    for (i, &vertex) in representative.iter().enumerate() {
        layer_order.entry(layers[vertex]).or_default().push(i);
    }
    let mut neighbors = vec![Vec::<(usize, u128)>::new(); clusters.len()];
    for edge in edges {
        let (a, b) = (edge.from, edge.to);
        if layers[representative[a]] != layers[representative[b]]
            && let Some(weight) = edge.weight
        {
            neighbors[a].push((b, u128::from(weight)));
            neighbors[b].push((a, u128::from(weight)));
        }
    }
    let mut positions = vec![0_usize; clusters.len()];
    let set_positions = |positions: &mut [usize], indexes: &[usize]| {
        for (position, &id) in indexes.iter().enumerate() {
            positions[id] = position;
        }
    };
    for indexes in layer_order.values() {
        set_positions(&mut positions, indexes);
    }
    let sweep = |indexes: &mut Vec<usize>, positions: &mut [usize]| {
        indexes.sort_by_cached_key(|&id| {
            let (sum, weight) = neighbors[id]
                .iter()
                .fold((0, 0), |(sum, weight), &(other, n)| {
                    (sum + positions[other] as u128 * n, weight + n)
                });
            let score = (sum * 1_000_000)
                .checked_div(weight)
                .unwrap_or(positions[id] as u128 * 1_000_000);
            (clusters[id], score, id)
        });
        set_positions(positions, indexes);
    };
    for indexes in layer_order.values_mut() {
        sweep(indexes, &mut positions);
    }
    for indexes in layer_order.values_mut().rev() {
        sweep(indexes, &mut positions);
    }
    representative
        .into_iter()
        .zip(positions)
        .map(|(vertex, ordinal)| NodeOrder {
            component: components[vertex],
            layer: layers[vertex],
            ordinal,
        })
        .collect()
}

/// A number for each vertex, shared by those that reach each other. Edges lead to higher ones.
pub(crate) fn components(graph: &[BTreeSet<usize>]) -> Vec<usize> {
    let mut reverse = vec![Vec::new(); graph.len()];
    for (from, next) in graph.iter().enumerate() {
        for &to in next {
            reverse[to].push(from);
        }
    }
    let mut finished = Vec::new();
    let mut visited = vec![false; graph.len()];
    for start in 0..graph.len() {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        let mut stack = vec![(start, graph[start].iter())];
        while let Some((id, next)) = stack.last_mut() {
            if let Some(&to) = next.next() {
                if !visited[to] {
                    visited[to] = true;
                    stack.push((to, graph[to].iter()));
                }
            } else {
                finished.push(*id);
                stack.pop();
            }
        }
    }
    // Kosaraju discovers components in topological order.
    let mut component = vec![None; graph.len()];
    let mut components = 0;
    for start in finished.into_iter().rev() {
        if component[start].is_some() {
            continue;
        }
        component[start] = Some(components);
        let mut stack = vec![start];
        while let Some(node) = stack.pop() {
            for &previous in &reverse[node] {
                if component[previous].is_none() {
                    component[previous] = Some(components);
                    stack.push(previous);
                }
            }
        }
        components += 1;
    }
    component.into_iter().flatten().collect()
}

fn levels(graph: &[BTreeSet<usize>]) -> (Vec<usize>, Vec<usize>) {
    let component = components(graph);
    let components = component.iter().max().map_or(0, |last| last + 1);
    let mut distance = vec![0; components];
    let mut successors = vec![BTreeSet::new(); components];
    for (from, edges) in graph.iter().enumerate() {
        for &to in edges {
            if component[from] != component[to] {
                successors[component[from]].insert(component[to]);
            }
        }
    }
    for from in (0..components).rev() {
        distance[from] = successors[from]
            .iter()
            .map(|&to| distance[to] + 1)
            .max()
            .unwrap_or_default();
    }
    let deepest = distance.iter().copied().max().unwrap_or_default();
    let layers = component.iter().map(|&c| deepest - distance[c]).collect();
    (component, layers)
}
