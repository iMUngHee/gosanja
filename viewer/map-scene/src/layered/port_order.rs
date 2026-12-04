use super::{
    Layers, VertexKey, display_positions, row_positions, sweep_hash, sweep_rows, terminal_lane,
};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Port(usize, usize);

type Segment = [Port; 2];
type Group = [Vec<Port>; 2];
type Position = (usize, usize);

struct Gap {
    groups: Vec<Group>,
    incident: [Vec<Port>; 2],
}

impl Gap {
    fn from_segments(segments: &[Segment]) -> Self {
        let mut adjacency = BTreeMap::<(usize, Port), Vec<Port>>::new();
        for &[from, to] in segments {
            adjacency.entry((0, from)).or_default().push(to);
            adjacency.entry((1, to)).or_default().push(from);
        }
        let mut groups = Vec::new();
        while let Some((&first, _)) = adjacency.first_key_value() {
            let mut group = [Vec::new(), Vec::new()];
            let mut visit = vec![first];
            while let Some((side, port)) = visit.pop() {
                if let Some(other) = adjacency.remove(&(side, port)) {
                    group[side].push(port);
                    visit.extend(other.into_iter().map(|port| (1 - side, port)));
                }
            }
            groups.push(group);
        }
        Self {
            groups,
            incident: [
                segments.iter().map(|segment| segment[0]).collect(),
                segments.iter().map(|segment| segment[1]).collect(),
            ],
        }
    }

    fn score(&self, slots: &[usize]) -> usize {
        let position = |Port(vertex, lane)| (slots[vertex], lane);
        let spans: Vec<_> = self
            .groups
            .iter()
            .map(|group| {
                group.each_ref().map(|ports| {
                    let mut points = ports.iter().copied().map(position);
                    let first = points.next().unwrap();
                    points.fold([first; 2], |[lo, hi], point| [lo.min(point), hi.max(point)])
                })
            })
            .collect();
        let mut score = 0;
        for (i, &[[a, b], [c, d]]) in spans.iter().enumerate() {
            for &[[e, f], [g, h]] in &spans[..i] {
                // Estimate one crossing of the first ports and one for each overlapping span.
                score += usize::from((a < e) != (c < g));
                score += usize::from(a.max(e) <= b.min(f));
                score += usize::from(c.max(g) <= d.min(h));
            }
        }
        score
    }
}

struct CrossingGraph {
    vertices: usize,
    gaps: Vec<Gap>,
    same_layer: Vec<[Vec<Segment>; 2]>,
    work: usize,
}

impl CrossingGraph {
    fn new(vertices: usize, between: &[Vec<Segment>], same_layer: Vec<[Vec<Segment>; 2]>) -> Self {
        let gaps: Vec<_> = between
            .iter()
            .map(|edges| Gap::from_segments(edges))
            .collect();
        let gap_work = gaps.iter().map(|gap| {
            let n = gap.groups.len();
            n.saturating_mul(n.saturating_sub(1)) / 2 + gap.incident[0].len().saturating_mul(2)
        });
        let layer_work = same_layer.iter().enumerate().map(|(rank, faces)| {
            let upper_incident = rank.checked_sub(1).map_or(0, |i| gaps[i].incident[1].len());
            let lower_incident = gaps.get(rank).map_or(0, |g| g.incident[0].len());
            faces[0]
                .len()
                .saturating_mul(faces[0].len().saturating_add(upper_incident))
                .saturating_add(
                    faces[1]
                        .len()
                        .saturating_mul(faces[1].len().saturating_add(lower_incident)),
                )
        });
        let work = gap_work
            .chain(layer_work)
            .fold(vertices, usize::saturating_add);
        Self {
            vertices,
            gaps,
            same_layer,
            work,
        }
    }

    fn score(&self, rows: &[Vec<usize>]) -> (usize, usize) {
        let slots = row_positions(rows, self.vertices);
        let between = self.gaps.iter().map(|gap| gap.score(&slots)).sum();
        let within = self
            .same_layer
            .iter()
            .enumerate()
            .map(|(rank, faces)| {
                let upper = rank
                    .checked_sub(1)
                    .map_or(&[][..], |i| &self.gaps[i].incident[1]);
                let lower = self.gaps.get(rank).map_or(&[][..], |g| &g.incident[0]);
                score_face(&faces[0], upper, &slots) + score_face(&faces[1], lower, &slots)
            })
            .sum();
        (between, within)
    }
}

fn score_face(links: &[Segment], incident: &[Port], slots: &[usize]) -> usize {
    let position = |Port(vertex, lane)| (slots[vertex], lane);
    let sorted = |segment: Segment| -> [Position; 2] {
        let [a, b] = segment.map(position);
        [a.min(b), a.max(b)]
    };
    let mut score = 0;
    for (i, &segment) in links.iter().enumerate() {
        let [a, b] = sorted(segment);
        for &other in &links[..i] {
            let [c, d] = sorted(other);
            score += usize::from(a < c && c < b && b < d || c < a && a < d && d < b);
        }
        score += incident
            .iter()
            .copied()
            .map(position)
            .filter(|&p| a < p && p < b)
            .count();
    }
    score
}

struct Projection {
    rows: Vec<Vec<usize>>,
    keys: Vec<VertexKey>,
    between: Vec<Vec<Segment>>,
    same_layer: Vec<[Vec<Segment>; 2]>,
    before: Vec<Vec<usize>>,
    after: Vec<Vec<usize>>,
    visible: usize,
}

impl Projection {
    fn from_layer(layer: &Layers, ids: &[u32]) -> Self {
        let mut rows = layer.rows.clone();
        let visible = layer.stable_ids.len();
        let mut rank = vec![0; visible];
        for (r, row) in rows.iter().enumerate() {
            for &v in row {
                rank[v] = r;
            }
        }
        let mut keys = layer.stable_ids.clone();
        let mut same_layer = vec![[Vec::new(), Vec::new()]; rows.len()];
        let mut between = vec![Vec::new(); rows.len().saturating_sub(1)];
        for (edge, path) in layer.paths.iter().enumerate() {
            let [upper, .., lower] = path.as_slice() else {
                continue;
            };
            let [u, l] = [rank[*upper], rank[*lower]];
            let back = layer.reversed[edge];
            let card_port = |v, upper| Port(v, terminal_lane(back, upper, edge));
            let mut stations = path.clone();
            if back {
                let first = keys.len();
                let last = first + 1;
                for (r, v) in [(u, first), (l, last)] {
                    rows[r].push(v);
                    keys.push((true, ids[edge], r));
                }
                stations[0] = first;
                *stations.last_mut().unwrap() = last;
                same_layer[u][0].push([card_port(*upper, true), Port(first, 0)]);
                same_layer[l][1].push([Port(last, 0), card_port(*lower, false)]);
            }
            let last_segment = stations.len() - 2;
            for (offset, &[a, b]) in stations.array_windows().enumerate() {
                let from = if !back && offset == 0 {
                    card_port(a, true)
                } else {
                    Port(a, 0)
                };
                let to = if !back && offset == last_segment {
                    card_port(b, false)
                } else {
                    Port(b, 0)
                };
                between[u + offset].push([from, to]);
            }
        }
        let mut before = vec![Vec::new(); keys.len()];
        let mut after = vec![Vec::new(); keys.len()];
        for &[Port(a, _), Port(b, _)] in between.iter().flatten() {
            before[b].push(a);
            after[a].push(b);
        }
        for [upper, lower] in &same_layer {
            for (segments, neighbors) in [(upper, &mut before), (lower, &mut after)] {
                for &[Port(a, _), Port(b, _)] in segments {
                    neighbors[a].push(b);
                    neighbors[b].push(a);
                }
            }
        }
        for neighbors in before.iter_mut().chain(&mut after) {
            neighbors.sort_unstable();
            neighbors.dedup();
        }
        Self {
            rows,
            keys,
            between,
            same_layer,
            before,
            after,
            visible,
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "sweeps and adjacent exchanges share the same candidate and work allowance"
)]
pub(super) fn order(layer: &mut Layers, ids: &[u32]) -> bool {
    const MAX_STARTS: usize = 7;
    const MAX_SWEEPS: usize = 16;
    const WORK_BUDGET: usize = 3_000_000;

    let graph = Projection::from_layer(layer, ids);
    let count = graph.keys.len();
    let counter = CrossingGraph::new(count, &graph.between, graph.same_layer.clone());
    if counter.work > WORK_BUDGET {
        return false;
    }
    let sweep_work = counter.work.saturating_add(count.saturating_mul(8));
    let mut remaining = WORK_BUDGET.saturating_sub(counter.work);
    let mut rows = graph.rows.clone();
    for row in &mut rows {
        row.sort_unstable_by_key(|&v| graph.keys[v]);
    }
    let mut best = rows.clone();
    let score_of = |rows: &[Vec<usize>]| {
        let (between, within) = counter.score(rows);
        between + within
    };
    let mut score = score_of(&best);
    for seed in 0..MAX_STARTS {
        if score == 0 || remaining < sweep_work.saturating_mul(2) {
            break;
        }
        remaining -= sweep_work;
        for row in &mut rows {
            row.sort_unstable_by_key(|&v| {
                let (dummy, id, rank) = graph.keys[v];
                let key = (u64::from(id) << 32) ^ ((rank as u64) << 1) ^ u64::from(dummy);
                (sweep_hash(key, seed), graph.keys[v])
            });
        }
        let mut positions = display_positions(&rows, count);
        let mut barycenters = vec![0.0; count];
        let mut local_score = usize::MAX;
        let mut stale = 0;
        for step in 0..MAX_SWEEPS {
            if score == 0 || remaining < sweep_work || stale == 2 {
                break;
            }
            remaining -= sweep_work;
            let up = (step + seed) % 2 == 1;
            let neighbors = if up { &graph.after } else { &graph.before };
            sweep_rows(
                &mut rows,
                neighbors,
                &mut positions,
                &graph.keys,
                &mut barycenters,
                up,
            );
            let candidate = score_of(&rows);
            if candidate < local_score {
                local_score = candidate;
                stale = 0;
            } else {
                stale += 1;
            }
            if candidate < score
                || candidate == score
                    && rows
                        .iter()
                        .flatten()
                        .map(|&v| graph.keys[v])
                        .cmp(best.iter().flatten().map(|&v| graph.keys[v]))
                        .is_lt()
            {
                best.clone_from(&rows);
                score = candidate;
            }
        }
    }
    for pass in 0..8 {
        let mut changed = false;
        for i in 0..best.len() {
            let rank = if pass % 2 == 0 { i } else { best.len() - i - 1 };
            for slot in 0..best[rank].len().saturating_sub(1) {
                if remaining < counter.work {
                    break;
                }
                remaining -= counter.work;
                best[rank].swap(slot, slot + 1);
                let candidate = score_of(&best);
                if candidate < score {
                    changed = true;
                    score = candidate;
                } else {
                    best[rank].swap(slot, slot + 1);
                }
            }
        }
        if !changed {
            break;
        }
    }
    for (rank, row) in best.iter_mut().enumerate() {
        row.sort_by_key(|&v| !(graph.before[v].is_empty() && graph.after[v].is_empty()));
        layer.rows[rank] = row.iter().copied().filter(|&v| v < graph.visible).collect();
    }
    true
}

#[test]
fn shared_ports_form_one_group_for_crossing_estimates() {
    let rows = vec![vec![0, 1], vec![2, 3, 4]];
    let port = |vertex| Port(vertex, 0);
    let a = [port(0), port(3)];
    let b = [port(0), port(4)];
    let c = [port(1), port(2)];
    let both_faces = vec![[vec![], vec![]]; 2];
    let bundled = CrossingGraph::new(5, &[vec![a, b, c]], both_faces.clone());
    assert_eq!(bundled.score(&rows), (1, 0));

    let distinct = [Port(0, 1), port(4)];
    let separate = CrossingGraph::new(5, &[vec![a, distinct, c]], both_faces);
    assert_eq!(separate.score(&rows), (2, 0));
}

#[test]
fn feedback_crosses_both_arcs_and_adjacent_layer_incidence() {
    let left = [Port(0, 0), Port(3, 0)];
    let right = [Port(1, 0), Port(4, 0)];
    let incident = [Port(1, 0), Port(2, 0), Port(2, 0), Port(3, 0)];
    assert_eq!(score_face(&[left, right], &incident, &[0, 1, 2, 3, 4]), 7);
}

#[test]
fn intersecting_port_groups_score_each_shared_interval() {
    let port = |vertex| Port(vertex, 0);
    let group = [[port(0), port(3)], [port(0), port(5)], [port(2), port(5)]];
    let other = [port(1), port(4)];
    let gap = Gap::from_segments(&[group[0], group[1], group[2], other]);
    assert_eq!(gap.score(&[0, 1, 2, 0, 1, 2]), 2);
    assert_eq!(gap.score(&[1, 0, 2, 0, 1, 2]), 2);
    assert_eq!(gap.score(&[1, 0, 2, 1, 0, 2]), 0);
}

#[test]
fn same_layer_arcs_cross_only_when_their_ends_alternate() {
    let slots = [0, 1, 2, 3, 4];
    for (a, b, expected) in [
        ([0, 3], [1, 4], 1),
        ([0, 4], [1, 3], 0),
        ([0, 2], [2, 4], 0),
        ([0, 1], [3, 4], 0),
        ([0, 3], [0, 4], 0),
        ([0, 4], [1, 4], 0),
        ([0, 4], [0, 4], 0),
    ] {
        let [a, b] = [a, b].map(|segment| segment.map(|vertex| Port(vertex, 0)));
        assert_eq!(score_face(&[a, b], &[], &slots), expected);
        assert_eq!(score_face(&[b, a], &[], &slots), expected);
    }
}
