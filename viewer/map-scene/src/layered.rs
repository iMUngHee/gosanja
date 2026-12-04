mod column_network;
mod port_order;

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

use crate::{
    EdgeInput, LayoutError, NodeInput, Point, Scene, layout::CARD_WIDTH,
    presentation::MAX_CARD_WIDTH,
};

const CARD_HEIGHT: f64 = 49.0;
const GRID: f64 = 12.0;
const STEM: f64 = 14.0;
const MARGIN: f64 = 16.0;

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

impl Scene {
    /// Lays out dependencies in display layers with shared orthogonal corridors.
    /// Each direction retains its endpoints, path, and identity for picking.
    /// Large projections use the regular top-down layout.
    ///
    /// # Errors
    ///
    /// Rejects repeated IDs, overlapping slots and edges with missing endpoints.
    pub fn layout_layered(
        nodes: Vec<NodeInput>,
        edges: Vec<EdgeInput>,
        widths: &BTreeMap<u32, f64>,
    ) -> Result<Self, LayoutError> {
        Self::layout_with_order_budget(nodes, edges, widths, 3_000_000)
    }

    fn layout_with_order_budget(
        nodes: Vec<NodeInput>,
        edges: Vec<EdgeInput>,
        widths: &BTreeMap<u32, f64>,
        order_budget: usize,
    ) -> Result<Self, LayoutError> {
        // The cycle-breaking pass scans the remaining vertices once per vertex.
        if nodes.len() > 256 || edges.len() > 2_048 {
            return Self::layout_top_down(nodes, edges, widths);
        }
        let mut scene = Self::fixed(nodes, edges)?;
        if let Some(mut layers) = Layers::new(&scene)
            && port_order::order(&mut layers, order_budget)
        {
            layers.place_and_route(&mut scene, widths);
            scene.uses_fixed_order = false;
            return Ok(scene);
        }
        Ok(scene.place_top_down(widths))
    }
}

impl Layers {
    fn new(scene: &Scene) -> Option<Self> {
        let count = scene.cards.len();
        let endpoints: Vec<_> = scene
            .connections
            .iter()
            .map(|c| (scene.indices[&c.edge.source], scene.indices[&c.edge.target]))
            .collect();
        let direction_weights: Vec<_> = scene
            .connections
            .iter()
            .map(|connection| {
                i64::from(
                    connection
                        .edge
                        .label
                        .parse::<u32>()
                        .unwrap_or(1)
                        .clamp(1, 999),
                )
            })
            .collect();
        let order = acyclic_order(count, &endpoints, &direction_weights);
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
            stable_ids.push((false, scene.cards[vertex].node.id, 0));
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
                stable_ids.push((true, scene.connections[edge].edge.id, level));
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

    fn place_and_route(&self, scene: &mut Scene, widths: &BTreeMap<u32, f64>) {
        let mut faces = vec![[BTreeMap::new(), BTreeMap::new()]; scene.cards.len()];
        for (edge, path) in self.paths.iter().enumerate() {
            let upper = path[0];
            let (lower, face, lane) = if let [.., lower] = path.as_slice()
                && path.len() > 1
            {
                let back = self.reversed[edge];
                faces[upper][1]
                    .entry(terminal_lane(back, true, edge))
                    .or_insert_with(Vec::new)
                    .push((edge, 0));
                (*lower, 0, terminal_lane(back, false, edge))
            } else {
                let lane = usize::MAX / 2 + 2 * edge + 1;
                faces[upper][1]
                    .entry(lane)
                    .or_insert_with(Vec::new)
                    .push((edge, 0));
                (upper, 1, lane + 1)
            };
            faces[lower][face]
                .entry(lane)
                .or_insert_with(Vec::new)
                .push((edge, 1));
        }

        let mut ports = vec![[0.0; 2]; self.paths.len()];
        for (vertex, card) in scene.cards.iter_mut().enumerate() {
            let mut extent: f64 = 0.0;
            for face in &faces[vertex] {
                let middle = units(face.len().saturating_sub(1)) / 2.0;
                for (i, terminals) in face.values().enumerate() {
                    let offset = (units(i) - middle).round() * GRID;
                    extent = extent.max(offset.abs());
                    for &(edge, end) in terminals {
                        ports[edge][end] = offset;
                    }
                }
            }
            let width = widths
                .get(&card.node.id)
                .copied()
                .filter(|width| width.is_finite())
                .unwrap_or(CARD_WIDTH)
                .clamp(CARD_WIDTH, MAX_CARD_WIDTH);
            card.size = [width.max(2.0 * (extent + GRID)), CARD_HEIGHT];
        }

        let centers = self.centers(scene);
        self.route(scene, &centers, &ports);
    }

    fn centers(&self, scene: &Scene) -> Vec<f64> {
        let card_count = scene.cards.len();
        let mut columns = vec![0; self.stable_ids.len()];
        let mut widths = Vec::new();
        let mut rows = Vec::with_capacity(self.rows.len());
        for row in &self.rows {
            let mut compact = Vec::new();
            let mut aisle = None;
            for &vertex in row {
                let width = if let Some(card) = scene.cards.get(vertex) {
                    aisle = None;
                    card.size[0]
                } else if let Some(column) = aisle {
                    columns[vertex] = column;
                    continue;
                } else {
                    aisle = Some(widths.len());
                    0.0
                };
                columns[vertex] = widths.len();
                compact.push(widths.len());
                widths.push(width);
            }
            rows.push(compact);
        }

        let links: BTreeSet<_> = self
            .gaps
            .iter()
            .flatten()
            .map(|hop| (columns[hop.upper], columns[hop.lower]))
            .collect();
        #[expect(
            clippy::cast_possible_truncation,
            reason = "bounded widths are quantized to quarter units"
        )]
        let quantized: Vec<_> = widths
            .iter()
            .map(|width| (width * 4.0).ceil() as i64)
            .collect();
        let links: Vec<_> = links.into_iter().collect();
        // If the solver exhausts its budget, its last coordinates still satisfy
        // the separation constraints and can be used without an optimality certificate.
        let (positions, _) = column_network::solve(&quantized, &rows, &links, 56, 40);
        let mut positions: Vec<_> = positions
            .into_iter()
            .map(|x| f64::from(i32::try_from(x).expect("bounded quarter-unit coordinate")) / 4.0)
            .collect();

        // Snap to the port grid and retain clearance beside cards and between aisles.
        for row in rows {
            let mut right = f64::NEG_INFINITY;
            for column in row {
                let half = widths[column] / 2.0;
                let snapped = (positions[column] / GRID).round() * GRID;
                positions[column] = snapped.max(((right + half + GRID) / GRID).ceil() * GRID);
                right = positions[column] + half;
            }
        }
        debug_assert!(columns[..card_count].iter().all(|&c| widths[c] > 0.0));
        columns
            .into_iter()
            .map(|column| positions[column])
            .collect()
    }

    fn route(&self, scene: &mut Scene, centers: &[f64], ports: &[Point]) {
        let mut routes = vec![Vec::new(); self.paths.len()];
        let mut top = MARGIN;
        for (row, hops) in self.rows.iter().zip(&self.gaps) {
            for &vertex in row {
                if let Some(card) = scene.cards.get_mut(vertex) {
                    card.origin = [centers[vertex] - card.size[0] / 2.0, top];
                }
            }
            let bottom = top + CARD_HEIGHT;
            let bend = bottom + STEM;
            let next = bend + STEM;
            for &Hop { edge, upper, lower } in hops {
                let path = &self.paths[edge];
                let from = centers[upper]
                    + if upper == path[0] {
                        ports[edge][0]
                    } else {
                        0.0
                    };
                let to = centers[lower]
                    + if Some(&lower) == path.last() {
                        ports[edge][1]
                    } else {
                        0.0
                    };
                routes[edge].extend([[from, bottom], [from, bend], [to, bend], [to, next]]);
            }
            top = next;
        }

        for (edge, connection) in scene.connections.iter_mut().enumerate() {
            let mut points = std::mem::take(&mut routes[edge]);
            if let [vertex] = self.paths[edge].as_slice() {
                let [from, to] = ports[edge].map(|offset| centers[*vertex] + offset);
                let bottom = scene.cards[*vertex].origin[1] + CARD_HEIGHT;
                let bend = bottom + STEM;
                points = vec![[from, bottom], [from, bend], [to, bend], [to, bottom]];
            }
            if self.reversed[edge] {
                points.reverse();
            }
            connection.points = simplify(points);
            let [.., approach, end] = connection.points.as_slice() else {
                unreachable!("every direction has a departure and arrival");
            };
            let stem = (approach[1] - end[1]).clamp(-36.0, 36.0);
            connection.label_at = [end[0], end[1] + stem / 2.0];
        }
    }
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

fn simplify(points: Vec<Point>) -> Vec<Point> {
    let mut result: Vec<Point> = Vec::with_capacity(points.len());
    for point in points {
        while let [.., [ax, ay], [bx, by]] = result.as_slice() {
            if ((*ax - *bx).abs() < 1e-8 && (*bx - point[0]).abs() < 1e-8)
                || ((*ay - *by).abs() < 1e-8 && (*by - point[1]).abs() < 1e-8)
            {
                result.pop();
            } else {
                break;
            }
        }
        if result.last() != Some(&point) {
            result.push(point);
        }
    }
    result
}

#[test]
fn port_order_budget_falls_back_without_losing_directions() {
    let nodes: Vec<_> = (0..3)
        .map(|id| NodeInput {
            id,
            rank: id,
            ordinal: 0,
            label: String::new(),
        })
        .collect();
    let edges = vec![EdgeInput {
        id: 0,
        source: 0,
        target: 2,
        label: "1".into(),
    }];
    let widths = BTreeMap::new();
    let fallback =
        Scene::layout_with_order_budget(nodes.clone(), edges.clone(), &widths, 1).unwrap();
    let layered = Scene::layout_layered(nodes.clone(), edges.clone(), &widths).unwrap();
    assert_eq!(
        fallback,
        Scene::layout_top_down(nodes, edges, &widths).unwrap()
    );
    assert_ne!(fallback, layered);
}
