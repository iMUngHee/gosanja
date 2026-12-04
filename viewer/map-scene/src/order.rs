use std::{cmp::Ordering, collections::BTreeMap};

use crate::{
    Point, Scene,
    layout::{CARD_HEIGHT, CARD_WIDTH, ROW_STEP},
    routing::{self, Vertex},
    scope_requires_groups,
};

const SWEEPS: usize = 12;
const MAX_CANDIDATES: usize = 144;
pub(crate) const MAX_OPTIMIZED_EDGES: usize = 96;
const MAX_WORK: usize = 72_000_000;

#[derive(Clone, Copy)]
pub(crate) struct SearchBudget {
    work: usize,
    candidates: usize,
}

impl SearchBudget {
    pub(crate) const FULL: Self = Self {
        work: MAX_WORK,
        candidates: MAX_CANDIDATES,
    };

    pub(crate) fn split(self, divisor: usize) -> (Self, Self) {
        let first = Self {
            work: self.work / divisor,
            candidates: self.candidates / divisor,
        };
        (
            first,
            Self {
                work: self.work - first.work,
                candidates: self.candidates - first.candidates,
            },
        )
    }

    fn spend(&mut self, spent: Self) {
        self.work -= spent.work;
        self.candidates -= spent.candidates;
    }
}

#[cfg(test)]
thread_local! {
    static SEARCH_SPENT: std::cell::RefCell<Vec<(SearchBudget, SearchBudget)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

pub(crate) fn refine(fixed: Scene) -> Scene {
    let mut budget = SearchBudget::FULL;
    refine_with_budget(fixed, &mut budget, &[]).0
}

pub(crate) fn refine_with_budget(
    fixed: Scene,
    budget: &mut SearchBudget,
    rings: &[Vec<u32>],
) -> (Scene, Option<Score>) {
    if scope_requires_groups(fixed.cards.len())
        || !(2..=MAX_OPTIMIZED_EDGES).contains(&fixed.connections.len())
    {
        return (fixed, None);
    }
    let graph = Layered::new(&fixed, rings);
    let (limit, fixed_work, candidate_work) = graph.candidate_budget(&fixed, *budget);
    if limit == 0 {
        return (fixed, None);
    }
    let (scene, best_score, spent) = search_orders(fixed, &graph, limit);
    let cost = SearchBudget {
        work: fixed_work + spent * candidate_work,
        candidates: spent,
    };
    #[cfg(test)]
    SEARCH_SPENT.with_borrow_mut(|trace| trace.push((*budget, cost)));
    budget.spend(cost);
    (scene, best_score)
}

fn search_orders(fixed: Scene, graph: &Layered, limit: usize) -> (Scene, Option<Score>, usize) {
    let mut ranks = graph.initial.clone();
    let mut positions = vec![0; graph.layer_at.len()];
    let mut best_ranks = ranks.clone();
    let mut best_score = graph.ring_arcs.is_empty().then(|| score(&fixed));
    let mut best = None;
    let mut flipped = vec![false; graph.paths.len()];
    let mut examine = |trial: &[Vec<usize>], flipped: &[bool]| {
        let scene = graph.scene(&fixed, trial, flipped);
        let trial_score = score(&scene);
        if best_score.is_none_or(|score| trial_score.cmp(score).is_lt()) {
            best = Some(scene);
            best_score = Some(trial_score);
            true
        } else {
            false
        }
    };

    examine(&ranks, &flipped);
    let mut spent = 1;
    for include_same_layer in [false, true] {
        ranks.clone_from(&graph.initial);
        for rank in &ranks {
            set_positions(rank, &mut positions);
        }
        let mut last = ranks.clone();
        for pass in 0..SWEEPS.min(limit - spent) {
            graph.sweep(
                &mut ranks,
                &mut positions,
                pass % 2 == 0,
                include_same_layer,
            );
            if ranks != last {
                if examine(&ranks, &flipped) {
                    best_ranks.clone_from(&ranks);
                }
                last.clone_from(&ranks);
                spent += 1;
            } else if pass % 2 == 1 {
                break;
            }
        }
    }

    let mut swap_sites: Vec<_> = best_ranks
        .iter()
        .enumerate()
        .flat_map(|(layer, rank)| {
            rank.array_windows()
                .enumerate()
                .filter_map(move |(slot, &[left, right])| {
                    let degree = graph.neighbors[left].len() + graph.neighbors[right].len();
                    (!graph.ring_member(left) && !graph.ring_member(right)).then_some((
                        std::cmp::Reverse(degree),
                        layer,
                        slot + 1,
                    ))
                })
        })
        .collect();
    swap_sites.sort_unstable();
    let revisit = if graph.arcs.is_empty() {
        0
    } else {
        swap_sites.len().min(limit / 6)
    };
    let arc_limit = limit - revisit;
    let swap_limit = arc_limit - (graph.arcs.len() * 2).min(limit / 3);
    let swap = |ranks: &mut [Vec<usize>], (_, layer, slot): (_, usize, usize)| {
        ranks[layer].swap(slot - 1, slot);
    };
    spent += improve(
        best_ranks.as_mut_slice(),
        &swap_sites,
        swap_limit.saturating_sub(spent),
        swap,
        |ranks| examine(ranks, &flipped),
    );
    spent += improve(
        flipped.as_mut_slice(),
        &graph.arcs,
        arc_limit.saturating_sub(spent),
        |sides, arc| sides[arc] = !sides[arc],
        |sides| examine(&best_ranks, sides),
    );
    spent += improve(
        best_ranks.as_mut_slice(),
        &swap_sites,
        limit - spent,
        swap,
        |ranks| examine(ranks, &flipped),
    );
    (best.unwrap_or(fixed), best_score, spent)
}

fn improve<State: ?Sized, Choice: Copy>(
    state: &mut State,
    choices: &[Choice],
    budget: usize,
    mut change: impl FnMut(&mut State, Choice),
    mut examine: impl FnMut(&State) -> bool,
) -> usize {
    let mut spent = 0;
    while spent < budget {
        let mut improved = false;
        for &choice in choices.iter().take(budget - spent) {
            change(state, choice);
            if examine(state) {
                improved = true;
            } else {
                change(state, choice);
            }
            spent += 1;
        }
        if !improved {
            break;
        }
    }
    spent
}

struct Layered {
    slots: Vec<Vec<usize>>,
    initial: Vec<Vec<usize>>,
    paths: Vec<Vec<usize>>,
    arcs: Vec<usize>,
    layer_at: Vec<usize>,
    neighbors: Vec<Vec<usize>>,
    ring_arcs: BTreeMap<usize, bool>,
    ring_members: u32,
}

impl Layered {
    fn candidate_budget(&self, fixed: &Scene, budget: SearchBudget) -> (usize, usize, usize) {
        let fixed_segments: usize = fixed
            .connections
            .iter()
            .map(|edge| edge.points.len() - 1)
            .sum();
        let legs: usize = self.paths.iter().map(|path| path.len() - 1).sum();
        // A leg has up to three segments. Lane insertion and reinsertion also
        // compare pairs of legs, and each trial rebuilds the scene.
        let work = 20 * legs * legs + 16 * (legs + self.layer_at.len());
        let fixed_work = fixed_segments * fixed_segments;
        (
            (budget.work.saturating_sub(fixed_work) / work).min(budget.candidates),
            fixed_work,
            work,
        )
    }

    fn new(scene: &Scene, rings: &[Vec<u32>]) -> Self {
        let mut start = 0;
        let mut layer_at = Vec::with_capacity(scene.cards.len());
        let slots: Vec<Vec<usize>> = scene
            .cards
            .chunk_by(|a, b| a.node.rank == b.node.rank)
            .enumerate()
            .map(|(layer, cards)| {
                let end = start + cards.len();
                layer_at.extend(std::iter::repeat_n(layer, cards.len()));
                let slots = (start..end).collect();
                start = end;
                slots
            })
            .collect();
        let mut initial = slots.clone();
        let mut neighbors = vec![Vec::new(); layer_at.len()];
        let mut paths = Vec::with_capacity(scene.connections.len());
        let mut arcs = Vec::new();
        for connection in &scene.connections {
            let from = scene.indices[&connection.edge.source];
            let to = scene.indices[&connection.edge.target];
            let left = layer_at[from];
            let right = layer_at[to];
            if left == right {
                arcs.push(paths.len());
            }
            let start = left.min(right);
            let end = left.max(right);
            let mut path = vec![from];
            for layer in (start + 1)..end {
                let layer = if left < right {
                    layer
                } else {
                    start + end - layer
                };
                let id = layer_at.len();
                layer_at.push(layer);
                neighbors.push(Vec::new());
                initial[layer].push(id);
                path.push(id);
            }
            path.push(to);
            for pair in path.windows(2) {
                if pair[0] != pair[1] {
                    neighbors[pair[0]].push(pair[1]);
                    neighbors[pair[1]].push(pair[0]);
                }
            }
            paths.push(path);
        }
        let mut graph = Self {
            slots,
            initial,
            paths,
            arcs,
            layer_at,
            neighbors,
            ring_arcs: BTreeMap::new(),
            ring_members: 0,
        };
        for ring in rings {
            graph.place_ring(scene, ring);
        }
        graph
            .arcs
            .retain(|edge| !graph.ring_arcs.contains_key(edge));
        graph
    }

    fn place_ring(&mut self, scene: &Scene, ring: &[u32]) {
        let members: Vec<_> = ring.iter().map(|id| scene.indices[id]).collect();
        let mask = members.iter().fold(0_u32, |mask, &node| mask | (1 << node));
        self.ring_members |= mask;
        let slots = &mut self.initial[self.layer_at[members[0]]];
        for (slot, &member) in slots
            .iter_mut()
            .filter(|slot| members.contains(slot))
            .zip(&members)
        {
            *slot = member;
        }
        for &edge in &self.arcs {
            let source = self.paths[edge][0];
            let target = self.paths[edge][1];
            let Some(index) = members.iter().position(|&member| member == source) else {
                continue;
            };
            let next = (index + 1) % members.len();
            if members[next] == target {
                self.ring_arcs.insert(edge, next != 0);
            }
        }
    }

    fn sweep(
        &self,
        ranks: &mut [Vec<usize>],
        positions: &mut [usize],
        forward: bool,
        include_same_layer: bool,
    ) {
        for n in 0..ranks.len() {
            let layer = if forward { n } else { ranks.len() - n - 1 };
            let rank = &mut ranks[layer];
            rank.sort_unstable_by_key(|&id| {
                if self.ring_member(id) {
                    return (positions[id], positions[id], id);
                }
                let (sum, count) = self.neighbors[id]
                    .iter()
                    .fold((0, 0), |(sum, count), &peer| {
                        let peer_layer = self.layer_at[peer];
                        let weight = if (forward && peer_layer < layer)
                            || (!forward && peer_layer > layer)
                        {
                            2
                        } else {
                            usize::from(include_same_layer && peer_layer == layer)
                        };
                        (sum + positions[peer] * weight, count + weight)
                    });
                let center = sum.checked_div(count).unwrap_or(positions[id]);
                (center, positions[id], id)
            });
            set_positions(rank, positions);
        }
    }

    fn ring_member(&self, id: usize) -> bool {
        id < crate::MAX_SCOPE_CARDS && self.ring_members & (1 << id) != 0
    }

    fn scene(&self, fixed: &Scene, ranks: &[Vec<usize>], flipped: &[bool]) -> Scene {
        let real = fixed.cards.len();
        let mut vertices = vec![
            Vertex {
                rank: 0,
                previous_rank: None,
                origin: [0.0; 2]
            };
            self.layer_at.len()
        ];
        let mut cards = Vec::with_capacity(real);
        let mut indices = BTreeMap::new();
        for (layer, rank) in ranks.iter().enumerate() {
            let slots = &self.slots[layer];
            let first = &fixed.cards[slots[0]];
            let rank_number = first.node.rank;
            let previous_rank = layer
                .checked_sub(1)
                .map(|index| fixed.cards[self.slots[index][0]].node.rank);
            let x = first.origin[0] + CARD_WIDTH / 2.0;
            // Stagger opposite banks in the channel so equally spaced ports stay distinct.
            let stagger = if layer % 2 == 0 {
                0.0
            } else {
                std::f64::consts::SQRT_2
            };
            let mut previous = first.origin[1] - ROW_STEP;
            let mut slots = slots.iter().copied().peekable();
            for run in rank.chunk_by(|&a, &b| (a < real) == (b < real)) {
                if run[0] < real {
                    for &id in run {
                        let slot = &fixed.cards[slots.next().expect("each real card has a slot")];
                        let mut card = fixed.cards[id].clone();
                        card.origin = slot.origin;
                        card.node.ordinal = slot.node.ordinal;
                        vertices[id] = Vertex {
                            rank: rank_number,
                            previous_rank,
                            origin: [card.origin[0], card.origin[1] + stagger],
                        };
                        indices.insert(card.node.id, cards.len());
                        previous = card.origin[1];
                        cards.push(card);
                    }
                } else {
                    let floor = previous + CARD_HEIGHT + 2.0;
                    let ceiling = slots
                        .peek()
                        .map_or(previous + ROW_STEP, |&slot| fixed.cards[slot].origin[1]);
                    let gap = (ceiling - floor - 2.0) * routing::lane_fraction(run.len());
                    for (position, &id) in (1_u32..).zip(run) {
                        let y = floor + f64::from(position) * gap + stagger;
                        vertices[id] = Vertex {
                            rank: rank_number,
                            previous_rank,
                            origin: [x, y],
                        };
                    }
                }
            }
        }
        let mut scene = Scene {
            cards,
            indices,
            connections: fixed.connections.clone(),
            uses_fixed_order: false,
        };
        routing::route(&mut scene, &self.paths, &vertices, flipped, &self.ring_arcs);
        scene
    }
}

fn set_positions(rank: &[usize], positions: &mut [usize]) {
    for (slot, &id) in rank.iter().enumerate() {
        positions[id] = (slot * 2 + 1) * 1024 / (rank.len() * 2);
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Score {
    pub(crate) crossings: usize,
    shared: f64,
}

impl Score {
    pub(crate) fn cmp(self, other: Self) -> Ordering {
        self.crossings
            .cmp(&other.crossings)
            .then_with(|| self.shared.total_cmp(&other.shared))
    }
}

#[derive(Clone, Copy)]
struct Segment {
    vertical: bool,
    axis: f64,
    start: f64,
    end: f64,
}

fn segment([ax, ay]: Point, [bx, by]: Point) -> Option<Segment> {
    if ax.total_cmp(&bx).is_eq() && ay.total_cmp(&by).is_ne() {
        Some(Segment {
            vertical: true,
            axis: ax,
            start: ay.min(by),
            end: ay.max(by),
        })
    } else if ay.total_cmp(&by).is_eq() && ax.total_cmp(&bx).is_ne() {
        Some(Segment {
            vertical: false,
            axis: ay,
            start: ax.min(bx),
            end: ax.max(bx),
        })
    } else {
        None
    }
}

pub(crate) fn score(scene: &Scene) -> Score {
    let paths: Vec<Vec<_>> = scene
        .connections
        .iter()
        .map(|edge| {
            edge.points
                .windows(2)
                .filter_map(|pair| segment(pair[0], pair[1]))
                .collect()
        })
        .collect();
    let mut score = Score {
        crossings: 0,
        shared: 0.0,
    };
    for (i, path) in paths.iter().enumerate() {
        for other in &paths[i + 1..] {
            for a in path {
                for b in other {
                    if a.vertical == b.vertical {
                        if a.axis.total_cmp(&b.axis).is_eq() {
                            score.shared += (a.end.min(b.end) - a.start.max(b.start)).max(0.0);
                        }
                    } else {
                        let (column, row) = if a.vertical { (a, b) } else { (b, a) };
                        score.crossings += usize::from(
                            column.start < row.axis
                                && row.axis < column.end
                                && row.start < column.axis
                                && column.axis < row.end,
                        );
                    }
                }
            }
        }
    }
    score
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EdgeInput, NodeInput};

    #[test]
    fn long_paths_exceed_budget_within_card_and_edge_caps() {
        let nodes: Vec<_> = (0..24)
            .map(|id| NodeInput {
                id,
                rank: id,
                ordinal: 0,
                label: id.to_string(),
            })
            .collect();
        let edges: Vec<_> = (0..96)
            .map(|id| {
                let (source, target) = if id % 2 == 0 { (0, 23) } else { (23, 0) };
                EdgeInput {
                    id,
                    source,
                    target,
                    label: String::new(),
                }
            })
            .collect();
        let raw = Scene::fixed(nodes.clone(), edges.clone()).unwrap();
        assert_eq!(
            Layered::new(&raw, &[])
                .candidate_budget(&raw, SearchBudget::FULL)
                .0,
            0
        );
        let scene = Scene::layout(nodes.clone(), edges.clone()).unwrap();
        assert!(scene.uses_fixed_order());
        assert_eq!(scene, Scene::layout_fixed(nodes, edges).unwrap());
    }

    #[test]
    fn inexpensive_paths_still_cap_the_number_of_candidates() {
        let raw = Scene::fixed(
            [0, 1]
                .into_iter()
                .map(|id| NodeInput {
                    id,
                    rank: id,
                    ordinal: 0,
                    label: String::new(),
                })
                .collect(),
            [0, 1]
                .into_iter()
                .map(|id| EdgeInput {
                    id,
                    source: 0,
                    target: 1,
                    label: String::new(),
                })
                .collect(),
        )
        .unwrap();
        let graph = Layered::new(&raw, &[]);
        let (original, split) = SearchBudget::FULL.split(4);
        let (plain, ring) = split.split(2);
        assert_eq!(graph.candidate_budget(&raw, SearchBudget::FULL).0, 144);
        assert_eq!(graph.candidate_budget(&raw, original).0, 36);
        assert_eq!(graph.candidate_budget(&raw, plain).0, 54);
        assert_eq!(graph.candidate_budget(&raw, ring).0, 54);
        assert_eq!(original.work + plain.work + ring.work, MAX_WORK);
        assert_eq!(original.work, 18_000_000);
        let (_, score, spent) = search_orders(raw, &graph, 2);
        assert!(score.is_some());
        assert!((1..=2).contains(&spent));
    }

    #[test]
    fn readable_search_charges_all_topology_and_ring_trials_to_one_limit() {
        let nodes: Vec<_> = (0..8)
            .map(|id| NodeInput {
                id,
                rank: u32::from(id > 0),
                ordinal: id,
                label: id.to_string(),
            })
            .collect();
        let edges = [(0, 1), (0, 2), (1, 2), (2, 1), (1, 5), (4, 7), (3, 6)]
            .into_iter()
            .enumerate()
            .map(|(id, (source, target))| EdgeInput {
                id: u32::try_from(id).unwrap(),
                source,
                target,
                label: String::new(),
            })
            .collect();
        SEARCH_SPENT.with_borrow_mut(Vec::clear);
        Scene::layout_readable(nodes, edges, &BTreeMap::new()).unwrap();
        let work = SEARCH_SPENT.with_borrow_mut(std::mem::take);
        assert!(work.len() >= 3);
        assert_eq!(work[0].0.work, MAX_WORK / 4);
        assert_eq!(work[2].0.work, MAX_WORK - MAX_WORK / 4);
        assert_eq!(work[2].0.candidates, MAX_CANDIDATES - MAX_CANDIDATES / 4);
        assert_eq!(work[1].0.work, work[0].0.work - work[0].1.work);
        assert_eq!(
            work[1].0.candidates,
            work[0].0.candidates - work[0].1.candidates
        );
        assert!(work.iter().map(|(_, spent)| spent.work).sum::<usize>() <= MAX_WORK);
        assert!(
            work.iter()
                .map(|(_, spent)| spent.candidates)
                .sum::<usize>()
                <= MAX_CANDIDATES
        );
    }

    #[test]
    fn long_paths_cross_intermediate_columns_between_cards() {
        let nodes = [(1, 0), (2, 2), (3, 3), (4, 4)]
            .into_iter()
            .map(|(id, rank)| NodeInput {
                id,
                rank,
                ordinal: 0,
                label: id.to_string(),
            })
            .collect();
        let edges = [(6, 1, 4), (7, 4, 1)]
            .into_iter()
            .map(|(id, source, target)| EdgeInput {
                id,
                source,
                target,
                label: String::new(),
            })
            .collect();
        let fixed = Scene::fixed(nodes, edges).unwrap();
        let graph = Layered::new(&fixed, &[]);
        assert_eq!(graph.paths.iter().map(Vec::len).collect::<Vec<_>>(), [4, 4]);
        let scene = graph.scene(&fixed, &graph.initial, &[false, false]);
        assert!(score(&scene).shared < f64::EPSILON);
        for card in &scene.cards[1..3] {
            let [x, y] = card.origin;
            for edge in &scene.connections {
                for [a, b] in edge.points.array_windows() {
                    if a[0].min(b[0]) < x + CARD_WIDTH && x < a[0].max(b[0]) {
                        assert!(a[1].max(b[1]) < y || a[1].min(b[1]) > y + CARD_HEIGHT);
                    }
                }
            }
        }
    }

    #[test]
    fn refinement_preserves_sparse_rank_slots_and_reduces_a_crossing() {
        let nodes: Vec<_> = [(0, 0, 3), (1, 0, 5), (2, 1, 2), (3, 1, 6)]
            .into_iter()
            .map(|(id, rank, ordinal)| NodeInput {
                id,
                rank,
                ordinal,
                label: id.to_string(),
            })
            .collect();
        let edges = vec![
            EdgeInput {
                id: 0,
                source: 0,
                target: 3,
                label: String::new(),
            },
            EdgeInput {
                id: 1,
                source: 1,
                target: 2,
                label: String::new(),
            },
        ];
        let fixed = Scene::layout_fixed(nodes.clone(), edges.clone()).unwrap();
        let refined = Scene::layout(nodes.clone(), edges.clone()).unwrap();
        assert!(score(&refined).crossings < score(&fixed).crossings);
        let slots = |scene: &Scene| {
            scene
                .cards()
                .iter()
                .map(|card| (card.node.rank, card.node.ordinal))
                .collect::<Vec<_>>()
        };
        assert_eq!(slots(&refined), slots(&fixed));
        assert_eq!(
            refined,
            Scene::layout(
                nodes.into_iter().rev().collect(),
                edges.into_iter().rev().collect()
            )
            .unwrap()
        );
    }

    #[test]
    fn grouping_threshold_keeps_every_child_in_an_expanded_scene() {
        let nodes: Vec<_> = (0..25)
            .map(|id| NodeInput {
                id,
                rank: 0,
                ordinal: id,
                label: id.to_string(),
            })
            .collect();
        let edges = vec![
            EdgeInput {
                id: 0,
                source: 0,
                target: 24,
                label: String::new(),
            },
            EdgeInput {
                id: 1,
                source: 1,
                target: 23,
                label: String::new(),
            },
        ];
        assert!(!scope_requires_groups(24));
        assert!(scope_requires_groups(25));
        let expanded = Scene::layout(nodes.clone(), edges.clone()).unwrap();
        assert_eq!(expanded.cards().len(), 25);
        assert_eq!(expanded, Scene::layout_fixed(nodes, edges).unwrap());
    }
}
