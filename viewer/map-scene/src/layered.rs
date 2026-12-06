mod port_order;

use std::cmp::Reverse;

const ORDER_WORK: usize = 3_000_000;

/// Direction in which successive dependency layers are displayed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "transport", derive(serde::Serialize, serde::Deserialize))]
pub enum LayerDirection {
    /// Lay out layers from top to bottom.
    #[default]
    Down,
    /// Lay out layers from left to right.
    Right,
}

#[derive(Clone, Copy)]
struct Hop {
    edge: usize,
    upper: usize,
    lower: usize,
}

type VertexKey = (bool, u32, usize);

struct Layers {
    rows: Vec<Vec<usize>>,
    gaps: Vec<Vec<Hop>>,
    paths: Vec<Vec<usize>>,
    reversed: Vec<bool>,
    stable_ids: Vec<VertexKey>,
}

impl Layers {
    fn from_graph(
        nodes: &[u32],
        edges: &[u32],
        endpoints: &[(usize, usize)],
        direction_weights: &[i64],
    ) -> Option<Self> {
        let count = nodes.len();
        let order = acyclic_order(count, endpoints, direction_weights);
        let mut position = vec![0; count];
        for (i, &vertex) in order.iter().enumerate() {
            position[vertex] = i;
        }
        let reversed: Vec<_> = endpoints
            .iter()
            .map(|&(source, target)| position[source] > position[target])
            .collect();
        let ordered_edges: Vec<_> = endpoints
            .iter()
            .zip(&reversed)
            .map(|(&(source, target), &back)| {
                if back {
                    (target, source)
                } else {
                    (source, target)
                }
            })
            .collect();
        let mut out = vec![Vec::new(); count];
        for &(upper, lower) in &ordered_edges {
            if upper != lower {
                out[upper].push(lower);
            }
        }
        let rank = compact_ranks(&order, &out);
        let hops: usize = ordered_edges
            .iter()
            .map(|&(upper, lower)| rank[lower] - rank[upper])
            .sum();
        if hops > 4_096 {
            return None;
        }
        let depth = rank.iter().copied().max().unwrap_or(0) + 1;
        let mut rows = vec![Vec::new(); depth];
        let mut gaps = vec![Vec::new(); depth];
        let mut stable_ids = Vec::with_capacity(count);
        for (vertex, &y) in rank.iter().enumerate() {
            rows[y].push(vertex);
            stable_ids.push((false, nodes[vertex], 0));
        }
        let mut paths = Vec::with_capacity(endpoints.len());
        for (edge, (upper, lower)) in ordered_edges.into_iter().enumerate() {
            if upper == lower {
                paths.push(vec![upper]);
                continue;
            }
            let mut path = vec![upper];
            for (level, row) in rows
                .iter_mut()
                .enumerate()
                .take(rank[lower])
                .skip(rank[upper] + 1)
            {
                let dummy = stable_ids.len();
                stable_ids.push((true, edges[edge], level));
                row.push(dummy);
                path.push(dummy);
            }
            path.push(lower);
            for (gap, &[upper, lower]) in
                gaps.iter_mut().skip(rank[upper]).zip(path.array_windows())
            {
                gap.push(Hop { edge, upper, lower });
            }
            paths.push(path);
        }
        Some(Self {
            rows,
            gaps,
            paths,
            reversed,
            stable_ids,
        })
    }
}

/// Uses the shared cycle, rank and port order on an admitted sibling graph.
pub(crate) fn sibling_rows(nodes: &[u32], edges: &[(u32, usize, usize, i64)]) -> Vec<Vec<usize>> {
    let layers = if nodes.len() <= 256 && edges.len() <= 2_048 {
        let ids: Vec<_> = edges.iter().map(|edge| edge.0).collect();
        let endpoints: Vec<_> = edges.iter().map(|edge| (edge.1, edge.2)).collect();
        let weights: Vec<_> = edges.iter().map(|edge| edge.3).collect();
        Layers::from_graph(nodes, &ids, &endpoints, &weights)
    } else {
        None
    };
    let Some(mut layers) = layers else {
        // Keep the caller's stable order if the temporary-vertex graph would be too large.
        return (0..nodes.len())
            .collect::<Vec<_>>()
            .chunks(6)
            .map(<[_]>::to_vec)
            .collect();
    };
    let _ = port_order::order(&mut layers, ORDER_WORK);
    for row in &mut layers.rows {
        row.retain(|&index| index < nodes.len());
    }
    layers.rows.retain(|row| !row.is_empty());
    layers.rows
}

fn terminal_lane(back: bool, upper: bool, edge: usize) -> usize {
    let lane = if back == upper { 2 * edge + 1 } else { 0 };
    if back { usize::MAX / 2 + lane } else { lane }
}

fn compact_ranks(order: &[usize], out: &[Vec<usize>]) -> Vec<usize> {
    let count = order.len();
    let mut rank = vec![0; count];
    for &vertex in order {
        for &lower in &out[vertex] {
            rank[lower] = rank[lower].max(rank[vertex] + 1);
        }
    }
    let mut incoming = vec![Vec::new(); count];
    for (source, targets) in out.iter().enumerate() {
        for &target in targets {
            incoming[target].push(source);
        }
    }
    for _ in 0..4 {
        for &vertex in order.iter().rev() {
            let successors = &out[vertex];
            if !successors.is_empty() && successors.len() > incoming[vertex].len() {
                rank[vertex] = successors.iter().map(|&next| rank[next] - 1).min().unwrap();
            }
        }
        for &vertex in order {
            let predecessors = &incoming[vertex];
            if predecessors.len() > out[vertex].len() {
                rank[vertex] = predecessors
                    .iter()
                    .map(|&previous| rank[previous] + 1)
                    .max()
                    .unwrap();
            }
        }
    }
    rank
}

fn units(n: usize) -> f64 {
    f64::from(u32::try_from(n).expect("scene coordinate count fits in u32"))
}

fn acyclic_order(count: usize, edges: &[(usize, usize)], weights: &[i64]) -> Vec<usize> {
    let mut incoming = vec![Vec::new(); count];
    let mut outgoing = vec![Vec::new(); count];
    for (&(a, b), &weight) in edges.iter().zip(weights) {
        if a != b {
            incoming[b].push((a, weight));
            outgoing[a].push((b, weight));
        }
    }
    let mut indegree: Vec<i64> = incoming
        .iter()
        .map(|arcs| arcs.iter().map(|(_, weight)| weight).sum())
        .collect();
    let mut outdegree: Vec<i64> = outgoing
        .iter()
        .map(|arcs| arcs.iter().map(|(_, weight)| weight).sum())
        .collect();
    let mut alive = vec![true; count];
    let mut leading = Vec::with_capacity(count);
    let mut trailing = Vec::new();
    for _ in 0..count {
        let vertex = (0..count)
            .filter(|&v| alive[v])
            .max_by_key(|&v| {
                (
                    u8::from(indegree[v] == 0) * 2 + u8::from(outdegree[v] == 0),
                    outdegree[v] - indegree[v],
                    Reverse(v),
                )
            })
            .expect("one live node per remaining turn");
        alive[vertex] = false;
        if outdegree[vertex] == 0 && indegree[vertex] != 0 {
            trailing.push(vertex);
        } else {
            leading.push(vertex);
        }
        for &(before, weight) in &incoming[vertex] {
            if alive[before] {
                outdegree[before] -= weight;
            }
        }
        for &(after, weight) in &outgoing[vertex] {
            if alive[after] {
                indegree[after] -= weight;
            }
        }
    }
    leading.extend(trailing.into_iter().rev());
    leading
}

fn row_positions(rows: &[Vec<usize>], count: usize) -> Vec<usize> {
    let mut positions = vec![0; count];
    for row in rows {
        for (i, &vertex) in row.iter().enumerate() {
            positions[vertex] = i;
        }
    }
    positions
}

fn display_positions(rows: &[Vec<usize>], count: usize) -> Vec<usize> {
    let mut positions = vec![0; count];
    for row in rows {
        for (index, &vertex) in row.iter().enumerate() {
            positions[vertex] = ((index * 2 + 1) * 1024) / (row.len() * 2);
        }
    }
    positions
}

fn sweep_hash(key: u64, seed: usize) -> u64 {
    // SplitMix64's finalizer keeps the starting orders independent of the host hasher.
    let mut x = key.wrapping_add((seed as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn sweep_rows(
    rows: &mut [Vec<usize>],
    neighbors: &[Vec<usize>],
    positions: &mut [usize],
    stable_ids: &[(bool, u32, usize)],
    barycenters: &mut [f64],
    up: bool,
) {
    for i in 0..rows.len() {
        let i = if up { rows.len() - 1 - i } else { i };
        let row = &mut rows[i];
        for &v in row.iter() {
            barycenters[v] = if neighbors[v].is_empty() {
                units(positions[v])
            } else {
                units(neighbors[v].iter().map(|&n| positions[n]).sum()) / units(neighbors[v].len())
            };
        }
        row.sort_unstable_by(|&a, &b| {
            barycenters[a]
                .total_cmp(&barycenters[b])
                .then_with(|| stable_ids[a].cmp(&stable_ids[b]))
        });
        for (p, &v) in row.iter().enumerate() {
            positions[v] = ((p * 2 + 1) * 1024) / (row.len() * 2);
        }
    }
}
