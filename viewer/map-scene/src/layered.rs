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
const ORDER_WORK: usize = 3_000_000;

/// Direction in which successive dependency layers are displayed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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
        Self::layout_layered_in(nodes, edges, widths, LayerDirection::Down)
    }

    /// Lays out dependencies in the requested direction with upright card dimensions.
    /// Large projections retain their direction in the ranked fallback.
    ///
    /// # Errors
    ///
    /// Rejects repeated IDs, overlapping slots and edges with missing endpoints.
    pub fn layout_layered_in(
        nodes: Vec<NodeInput>,
        edges: Vec<EdgeInput>,
        widths: &BTreeMap<u32, f64>,
        direction: LayerDirection,
    ) -> Result<Self, LayoutError> {
        Self::layout_with_budgets(
            nodes,
            edges,
            widths,
            direction,
            ORDER_WORK,
            column_network::MAX_WORK,
        )
    }

    fn layout_with_budgets(
        nodes: Vec<NodeInput>,
        edges: Vec<EdgeInput>,
        widths: &BTreeMap<u32, f64>,
        direction: LayerDirection,
        order_budget: usize,
        solver_budget: usize,
    ) -> Result<Self, LayoutError> {
        // The cycle-breaking pass scans the remaining vertices once per vertex.
        let try_layers = nodes.len() <= 256 && edges.len() <= 2_048;
        let mut scene = Self::fixed(nodes, edges)?;
        if try_layers
            && let Some(mut layers) = Layers::new(&scene)
            && port_order::order(&mut layers, order_budget)
        {
            layers.place_and_route(&mut scene, widths, direction, solver_budget);
            scene.uses_fixed_order = false;
        } else {
            scene = scene.place_ranked_flow(widths, direction);
        }
        if direction == LayerDirection::Right {
            // Placement uses [cross, flow]. Expose ordinary screen coordinates to consumers.
            for card in &mut scene.cards {
                card.origin.swap(0, 1);
                card.size.swap(0, 1);
            }
            for connection in &mut scene.connections {
                for point in &mut connection.points {
                    point.swap(0, 1);
                }
                connection.label_at.swap(0, 1);
            }
        }
        Ok(scene)
    }
}

impl Layers {
    fn new(scene: &Scene) -> Option<Self> {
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
        let nodes: Vec<_> = scene.cards.iter().map(|card| card.node.id).collect();
        let edges: Vec<_> = scene.connections.iter().map(|c| c.edge.id).collect();
        Self::from_graph(&nodes, &edges, &endpoints, &direction_weights)
    }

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

    fn place_and_route(
        &self,
        scene: &mut Scene,
        widths: &BTreeMap<u32, f64>,
        direction: LayerDirection,
        solver_budget: usize,
    ) {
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
            let face = 2.0 * (extent + GRID);
            card.size = match direction {
                LayerDirection::Down => [width.max(face), CARD_HEIGHT],
                LayerDirection::Right => [CARD_HEIGHT.max(face), width],
            };
        }

        let centers = self.centers(scene, solver_budget);
        self.route(scene, &centers, &ports, direction);
    }

    fn centers(&self, scene: &Scene, solver_budget: usize) -> Vec<f64> {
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
        let (positions, _) =
            column_network::solve_with_budget(&quantized, &rows, &links, 56, 40, solver_budget);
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

    fn route(
        &self,
        scene: &mut Scene,
        centers: &[f64],
        ports: &[Point],
        direction: LayerDirection,
    ) {
        let mut routes = vec![Vec::new(); self.paths.len()];
        let mut top = MARGIN;
        for (row, hops) in self.rows.iter().zip(&self.gaps) {
            for &vertex in row {
                if let Some(card) = scene.cards.get_mut(vertex) {
                    card.origin = [centers[vertex] - card.size[0] / 2.0, top];
                }
            }
            let extent = match direction {
                LayerDirection::Down => CARD_HEIGHT,
                LayerDirection::Right => row
                    .iter()
                    .filter_map(|&vertex| scene.cards.get(vertex))
                    .map(|card| card.size[1])
                    .fold(0.0, f64::max),
            };
            let bottom = top + extent;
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
                let face = scene
                    .cards
                    .get(upper)
                    .map_or(bottom, |card| top + card.size[1]);
                routes[edge].extend([[from, face], [from, bend], [to, bend], [to, next]]);
            }
            top = next;
        }

        for (edge, connection) in scene.connections.iter_mut().enumerate() {
            let mut points = std::mem::take(&mut routes[edge]);
            if let [vertex] = self.paths[edge].as_slice() {
                let [from, to] = ports[edge].map(|offset| centers[*vertex] + offset);
                let card = &scene.cards[*vertex];
                let bottom = card.origin[1] + card.size[1];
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
    let fallback = Scene::layout_with_budgets(
        nodes.clone(),
        edges.clone(),
        &widths,
        LayerDirection::Down,
        1,
        column_network::MAX_WORK,
    )
    .unwrap();
    let layered = Scene::layout_layered(nodes.clone(), edges.clone(), &widths).unwrap();
    assert_eq!(
        fallback,
        Scene::layout_top_down(nodes.clone(), edges.clone(), &widths).unwrap()
    );
    assert_ne!(fallback, layered);
    let layout = |nodes, edges| {
        Scene::layout_with_budgets(
            nodes,
            edges,
            &widths,
            LayerDirection::Right,
            1,
            column_network::MAX_WORK,
        )
        .unwrap()
    };
    let right = layout(nodes.clone(), edges.clone());
    assert!(right.uses_fixed_order());
    assert_eq!(right.connections().len(), 1);
    assert!(right.cards()[0].origin[0] < right.cards()[1].origin[0]);
    assert_eq!(
        right,
        layout(
            nodes.into_iter().rev().collect(),
            edges.into_iter().rev().collect()
        )
    );
}

#[test]
fn work_exhaustion_after_a_pivot_keeps_the_better_placement_in_both_directions() {
    let nodes: Vec<_> = (0..8)
        .map(|id| NodeInput {
            id,
            rank: id / 2,
            ordinal: id % 2,
            label: String::new(),
        })
        .collect();
    let edges: Vec<_> = (0_u32..)
        .zip([(0, 3), (4, 7)])
        .map(|(id, (source, target))| EdgeInput {
            id,
            source,
            target,
            label: "1".into(),
        })
        .collect();
    let layers = Layers {
        rows: vec![vec![0, 1], vec![2, 3], vec![4, 5], vec![6, 7]],
        gaps: vec![
            vec![Hop {
                edge: 0,
                upper: 0,
                lower: 3,
            }],
            vec![],
            vec![Hop {
                edge: 1,
                upper: 4,
                lower: 7,
            }],
            vec![],
        ],
        paths: vec![vec![0, 3], vec![4, 7]],
        reversed: vec![false; 2],
        stable_ids: nodes.iter().map(|node| (false, node.id, 0)).collect(),
    };
    // Four row arcs, four weighted arcs and ten anchor arcs connect eleven vertices.
    let initial_work = 11 + 2 * 18;
    let one_pivot = 5 * 11 + 18;
    for direction in [LayerDirection::Down, LayerDirection::Right] {
        let place = |nodes, edges, budget| {
            let mut scene = Scene::fixed(nodes, edges).unwrap();
            layers.place_and_route(&mut scene, &BTreeMap::new(), direction, budget);
            scene
        };
        let starting = place(nodes.clone(), edges.clone(), initial_work);
        let partial = place(nodes.clone(), edges.clone(), initial_work + one_pivot);
        let finished = place(nodes.clone(), edges.clone(), column_network::MAX_WORK);
        let span = |scene: &Scene| {
            scene
                .connections
                .iter()
                .map(|connection| {
                    let (first, last) = (connection.points[0], connection.points.last().unwrap());
                    (first[0] - last[0]).abs()
                })
                .sum::<f64>()
        };
        assert!(span(&finished) < span(&partial));
        assert!(span(&partial) < span(&starting));
        for row in &layers.rows {
            let left = &partial.cards[row[0]];
            let right = &partial.cards[row[1]];
            assert!(left.origin[0] + left.size[0] < right.origin[0]);
        }
        assert_eq!(
            partial,
            place(
                nodes.iter().rev().cloned().collect(),
                edges.iter().rev().cloned().collect(),
                initial_work + one_pivot,
            ),
        );
    }
}
