use super::{Layers, display_positions, row_positions, sweep_hash, sweep_rows, terminal_lane};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Port(usize, usize);

type Segment = [Port; 2];
type Group = [Vec<Port>; 2];

struct Gap {
    groups: Vec<Group>,
    incidence: usize,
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
            incidence: segments.len() * 2,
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

struct Projection {
    gaps: Vec<Gap>,
    before: Vec<Vec<usize>>,
    after: Vec<Vec<usize>>,
}

impl Projection {
    fn from_layer(layer: &Layers) -> Self {
        let mut before = vec![Vec::new(); layer.stable_ids.len()];
        let mut after = vec![Vec::new(); layer.stable_ids.len()];
        let gaps = layer
            .gaps
            .iter()
            .map(|hops| {
                let segments: Vec<_> = hops
                    .iter()
                    .map(|hop| {
                        let edge = hop.edge;
                        let path = &layer.paths[edge];
                        let back = layer.reversed[edge];
                        let departure = if hop.upper == path[0] {
                            terminal_lane(back, true, edge)
                        } else {
                            0
                        };
                        let arrival = if Some(&hop.lower) == path.last() {
                            terminal_lane(back, false, edge)
                        } else {
                            0
                        };
                        before[hop.lower].push(hop.upper);
                        after[hop.upper].push(hop.lower);
                        // Both original directions use the same physical card faces.
                        [Port(hop.upper, departure), Port(hop.lower, arrival)]
                    })
                    .collect();
                Gap::from_segments(&segments)
            })
            .collect();
        for neighbors in before.iter_mut().chain(&mut after) {
            neighbors.sort_unstable();
            neighbors.dedup();
        }
        Self {
            gaps,
            before,
            after,
        }
    }

    fn score(&self, rows: &[Vec<usize>]) -> usize {
        let slots = row_positions(rows, self.before.len());
        self.gaps.iter().map(|gap| gap.score(&slots)).sum()
    }

    fn work(&self) -> usize {
        self.gaps.iter().fold(self.before.len(), |work, gap| {
            let groups = gap.groups.len();
            work + groups * groups.saturating_sub(1) / 2 + gap.incidence
        })
    }
}

pub(super) fn order(layer: &mut Layers, work_budget: usize) -> bool {
    const MAX_STARTS: usize = 7;
    const MAX_SWEEPS: usize = 16;
    let graph = Projection::from_layer(layer);
    let count = layer.stable_ids.len();
    let work = graph.work();
    if work > work_budget {
        return false;
    }
    let sweep_work = work + count * 8;
    let mut remaining = work_budget - work;
    let mut rows = layer.rows.clone();
    for row in &mut rows {
        row.sort_unstable_by_key(|&v| layer.stable_ids[v]);
    }
    let mut best = rows.clone();
    let mut score = graph.score(&best);
    for seed in 0..MAX_STARTS {
        if score == 0 || remaining < sweep_work.saturating_mul(2) {
            break;
        }
        remaining -= sweep_work;
        for row in &mut rows {
            row.sort_unstable_by_key(|&v| {
                let (dummy, id, rank) = layer.stable_ids[v];
                let key = (u64::from(id) << 32) ^ ((rank as u64) << 1) ^ u64::from(dummy);
                (sweep_hash(key, seed), layer.stable_ids[v])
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
                &layer.stable_ids,
                &mut barycenters,
                up,
            );
            let candidate = graph.score(&rows);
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
                        .map(|&v| layer.stable_ids[v])
                        .cmp(best.iter().flatten().map(|&v| layer.stable_ids[v]))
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
                if remaining < work {
                    break;
                }
                remaining -= work;
                best[rank].swap(slot, slot + 1);
                let candidate = graph.score(&best);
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
    for row in &mut best {
        row.sort_by_key(|&v| !(graph.before[v].is_empty() && graph.after[v].is_empty()));
    }
    layer.rows = best;
    true
}

#[test]
fn shared_ports_form_one_group_for_crossing_estimates() {
    let rows = vec![vec![0, 1], vec![2, 3, 4]];
    let port = |vertex| Port(vertex, 0);
    let a = [port(0), port(3)];
    let b = [port(0), port(4)];
    let c = [port(1), port(2)];
    let slots = row_positions(&rows, 5);
    assert_eq!(Gap::from_segments(&[a, b, c]).score(&slots), 1);

    let distinct = [Port(0, 1), port(4)];
    assert_eq!(Gap::from_segments(&[a, distinct, c]).score(&slots), 2);
}

#[test]
fn feedback_uses_the_actual_ports_on_both_rows() {
    let layer = Layers {
        rows: vec![vec![0, 1], vec![2, 3]],
        gaps: vec![
            vec![
                super::Hop {
                    edge: 0,
                    upper: 0,
                    lower: 3,
                },
                super::Hop {
                    edge: 1,
                    upper: 1,
                    lower: 2,
                },
            ],
            vec![],
        ],
        paths: vec![vec![0, 3], vec![1, 2]],
        reversed: vec![true, false],
        stable_ids: (0..4).map(|id| (false, id, 0)).collect(),
    };
    let graph = Projection::from_layer(&layer);
    assert!(graph.gaps[0].groups.contains(&[
        vec![Port(0, terminal_lane(true, true, 0))],
        vec![Port(3, terminal_lane(true, false, 0))],
    ]));
    assert_eq!(graph.before[3], [0]);
    assert_eq!(graph.after[0], [3]);
    assert_eq!(graph.score(&layer.rows), 1);
    assert_eq!(graph.score(&[vec![0, 1], vec![3, 2]]), 0);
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
