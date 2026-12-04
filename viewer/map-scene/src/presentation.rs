use std::{cmp::Reverse, collections::BTreeMap};

use crate::{
    EdgeInput, LayoutError, NodeInput, READABLE_LANE_PITCH, Scene,
    order::{self, MAX_OPTIMIZED_EDGES, SearchBudget},
    scope_requires_groups,
};

const CROWDED_RANK: usize = 6;
const WIDE_RANK_COUNT: usize = 8;
const STACKED_COLUMN_LIMIT: usize = 4;
pub(crate) const MAX_CARD_WIDTH: f64 = 65_536.0;

impl Scene {
    /// Lays out a map with optional world-space minimum widths keyed by card ID.
    /// Visual columns may subdivide a crowded input rank or stack adjacent sparse
    /// ranks. Cards retain their supplied IDs, ranks and ordinals.
    ///
    /// # Errors
    ///
    /// Rejects repeated IDs, overlapping node slots and edges with missing endpoints.
    pub fn layout_readable(
        nodes: Vec<NodeInput>,
        edges: Vec<EdgeInput>,
        widths: &BTreeMap<u32, f64>,
    ) -> Result<Self, LayoutError> {
        Self::layout_with_ring_option(nodes, edges, widths, true)
    }

    /// Computes the same readable layout while optionally skipping the ring candidate.
    ///
    /// # Errors
    ///
    /// Rejects repeated IDs, overlapping slots and edges with missing endpoints.
    pub fn layout_with_ring_option(
        nodes: Vec<NodeInput>,
        edges: Vec<EdgeInput>,
        widths: &BTreeMap<u32, f64>,
        ring_arcs: bool,
    ) -> Result<Self, LayoutError> {
        Self::readable(nodes, edges, widths, ring_arcs, true)
    }

    pub(crate) fn readable(
        nodes: Vec<NodeInput>,
        edges: Vec<EdgeInput>,
        widths: &BTreeMap<u32, f64>,
        ring_arcs: bool,
        compact_sparse: bool,
    ) -> Result<Self, LayoutError> {
        let fixed = Self::fixed(nodes, edges)?;
        let mut scene = disperse(fixed, ring_arcs, compact_sparse)?;
        crate::spacing::expand_at_pitch(&mut scene, READABLE_LANE_PITCH);
        widen_columns(&mut scene, widths);
        Ok(scene)
    }
}

fn disperse(fixed: Scene, ring_arcs: bool, compact_sparse: bool) -> Result<Scene, LayoutError> {
    if scope_requires_groups(fixed.cards.len())
        || !(2..=MAX_OPTIMIZED_EDGES).contains(&fixed.connections.len())
    {
        return Ok(order::refine(fixed));
    }
    let rings = small_cycles(&fixed);
    let ranks: Vec<_> = fixed
        .cards
        .chunk_by(|a, b| a.node.rank == b.node.rank)
        .map(|cards| {
            cards
                .iter()
                .map(|card| card.node.clone())
                .collect::<Vec<_>>()
        })
        .collect();
    let crowded = ranks.iter().any(|rank| rank.len() >= CROWDED_RANK);
    if !crowded && (!compact_sparse || ranks.len() < WIDE_RANK_COUNT) {
        return Ok(choose_rings(fixed, SearchBudget::FULL, &rings, ring_arcs).0);
    }

    let edges: Vec<_> = fixed
        .connections
        .iter()
        .map(|connection| connection.edge.clone())
        .collect();
    let nodes = if crowded {
        let mut incoming = BTreeMap::<u32, usize>::new();
        for edge in &edges {
            *incoming.entry(edge.target).or_default() += 1;
        }
        split(&ranks, &incoming, &rings)
    } else {
        // Stack adjacent sparse ranks in reading order to give wide scopes a
        // candidate with fewer columns. Keep semantic ranks on the result.
        let mut nodes = Vec::new();
        let mut remaining = ranks.iter().peekable();
        for column in 0_u32.. {
            let Some(rank) = remaining.next() else { break };
            let next = remaining.next_if(|next| rank.len() + next.len() <= STACKED_COLUMN_LIMIT);
            for (ordinal, node) in (0_u32..).zip(rank.iter().chain(next.into_iter().flatten())) {
                nodes.push(NodeInput {
                    rank: column,
                    ordinal,
                    ..node.clone()
                });
            }
        }
        nodes
    };
    let semantic: BTreeMap<_, _> = ranks.iter().flatten().map(|node| (node.id, node)).collect();
    let (original_budget, alternate_budget) = SearchBudget::FULL.split(4);
    let (mut best, best_score) = choose_rings(fixed, original_budget, &rings, ring_arcs);
    let alternate = Scene::fixed(nodes, edges)?;
    let (candidate, candidate_score) = choose_rings(alternate, alternate_budget, &rings, ring_arcs);
    if best_score
        .zip(candidate_score)
        .is_some_and(|(best, candidate)| {
            let score = candidate.cmp(best);
            score.is_lt() || (!crowded && score.is_eq())
        })
    {
        best = candidate;
        best.uses_fixed_order = false;
    }
    for card in &mut best.cards {
        card.node = semantic[&card.node.id].clone();
    }
    Ok(best)
}

fn choose_rings(
    fixed: Scene,
    mut budget: SearchBudget,
    rings: &[Vec<u32>],
    ring_arcs: bool,
) -> (Scene, Option<order::Score>) {
    if rings.is_empty() || !ring_arcs {
        return order::refine_with_budget(fixed, &mut budget, &[]);
    }
    // Try the local ring placement, then give the ordinary route search the
    // balance, including work the ring search ended without using.
    let (allowance, _) = budget.split(16);
    let mut ring_budget = allowance;
    let with_rings = order::refine_with_budget(fixed.clone(), &mut ring_budget, rings);
    budget.debit(allowance, ring_budget);
    let plain = order::refine_with_budget(fixed, &mut budget, &[]);
    if plain
        .1
        .zip(with_rings.1)
        .is_some_and(|(plain, ring)| ring.cmp(plain).is_le())
    {
        with_rings
    } else {
        plain
    }
}

fn small_cycles(scene: &Scene) -> Vec<Vec<u32>> {
    let cards = &scene.cards;
    let mut outgoing = vec![0_u32; cards.len()];
    for connection in &scene.connections {
        let source = scene.indices[&connection.edge.source];
        let target = scene.indices[&connection.edge.target];
        if source != target && cards[source].node.rank == cards[target].node.rank {
            outgoing[source] |= 1 << target;
        }
    }
    // Mutual reachability within a semantic rank identifies the original cycle.
    // A visual split can make part of a larger component look like a small ring.
    let mut reachable = outgoing.clone();
    for middle in 0..cards.len() {
        let from_middle = reachable[middle];
        for targets in &mut reachable {
            if *targets & (1 << middle) != 0 {
                *targets |= from_middle;
            }
        }
    }
    let mut rings = Vec::new();
    let mut assigned = 0_u32;
    for start in 0..cards.len() {
        if assigned & (1 << start) != 0 {
            continue;
        }
        let members: Vec<_> = (0..cards.len())
            .filter(|&node| {
                reachable[start] & (1 << node) != 0 && reachable[node] & (1 << start) != 0
            })
            .collect();
        let mask = members.iter().fold(0_u32, |mask, &node| mask | (1 << node));
        assigned |= mask;
        if !(2..=4).contains(&members.len())
            || members
                .iter()
                .any(|&node| (outgoing[node] & mask).count_ones() != 1)
        {
            continue;
        }
        let mut next = start;
        rings.push(
            members
                .iter()
                .map(|_| {
                    let id = cards[next].node.id;
                    next = (outgoing[next] & mask).trailing_zeros() as usize;
                    id
                })
                .collect(),
        );
    }
    rings
}

fn split(
    ranks: &[Vec<NodeInput>],
    incoming: &BTreeMap<u32, usize>,
    rings: &[Vec<u32>],
) -> Vec<NodeInput> {
    let mut rank_number = 0;
    let mut nodes = Vec::new();
    for rank in ranks {
        if rank.len() < CROWDED_RANK
            || rank
                .iter()
                .any(|node| rings.iter().any(|ring| ring.contains(&node.id)))
        {
            nodes.extend(rank.iter().cloned().map(|mut node| {
                node.rank = rank_number;
                node
            }));
            rank_number += 1;
            continue;
        }
        let mut rank = rank.clone();
        rank.sort_unstable_by_key(|node| {
            Reverse((incoming.get(&node.id).copied().unwrap_or(0), node.id))
        });
        // Give the bank with heavier fan-in more channel space per card.
        let first = rank.len() / 4;
        let second = first + (rank.len() - first) / 2;
        for column in [&rank[..first], &rank[first..second], &rank[second..]] {
            for (ordinal, mut node) in (0_u32..).zip(column.iter().cloned()) {
                node.rank = rank_number;
                node.ordinal = ordinal;
                nodes.push(node);
            }
            rank_number += 1;
        }
    }
    nodes
}

fn widen_columns(scene: &mut Scene, widths: &BTreeMap<u32, f64>) {
    let mut columns = Vec::new();
    let mut shift = 0.0;
    for cards in scene
        .cards
        .chunk_by(|a, b| a.origin[0].total_cmp(&b.origin[0]).is_eq())
    {
        let start = cards[0].origin[0];
        let width = cards[0].size[0];
        let wanted = cards
            .iter()
            .filter_map(|card| widths.get(&card.node.id).copied())
            .filter(|value| value.is_finite())
            .map(|value| value.min(MAX_CARD_WIDTH))
            .fold(width, f64::max);
        if wanted > width {
            let extra = wanted - width;
            columns.push((start, width, extra, shift));
            shift += extra;
        }
    }
    // Expanding only the column interiors preserves port contact, crossings, and
    // the pitch established by spacing, including for detours over a column.
    let x = |position: f64| {
        let before = columns.partition_point(|&(left, ..)| left < position);
        let Some(previous) = before.checked_sub(1) else {
            return position;
        };
        let (left, width, extra, shift) = columns[previous];
        position + shift + extra * ((position - left) / width).min(1.0)
    };
    for card in &mut scene.cards {
        let left = x(card.origin[0]);
        card.size[0] = x(card.origin[0] + card.size[0]) - left;
        card.origin[0] = left;
    }
    for connection in &mut scene.connections {
        for point in &mut connection.points {
            point[0] = x(point[0]);
        }
        connection.label_at = crate::layout::label_position(&connection.points);
    }
}
