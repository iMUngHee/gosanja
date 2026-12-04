use std::{cmp::Reverse, collections::BTreeMap};

use crate::{MINIMUM_LANE_PITCH, Point, READABLE_LANE_PITCH, Scene, layout::label_position};

const MAX_BUNDLE_CARDS: usize = 64;
const MAX_BUNDLE_EDGES: usize = 256;
const MAX_COMPARISONS: usize = 720_000;
const MAX_ANCHORS_PER_TRUNK: usize = 4;

/// An edge that shares its terminal approach with other directions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Branch {
    pub edge: u32,
    pub trunk: u32,
    pub at_target: bool,
}

#[derive(Clone, Copy)]
struct Segment {
    vertical: bool,
    axis: f64,
    span: [f64; 2],
}

impl Segment {
    fn new([a, b]: [Point; 2]) -> Option<Self> {
        if a[0].total_cmp(&b[0]).is_eq() && a[1].total_cmp(&b[1]).is_eq() {
            return None;
        }
        let vertical = a[0].total_cmp(&b[0]).is_eq();
        let along = usize::from(vertical);
        Some(Self {
            vertical,
            axis: a[1 - along],
            span: [a[along].min(b[along]), a[along].max(b[along])],
        })
    }

    fn crowds(self, other: Self, pitch: f64) -> bool {
        self.vertical == other.vertical
            && (self.axis - other.axis).abs() < pitch - 1e-6
            && self.span[0] < other.span[1]
            && other.span[0] < self.span[1]
    }

    fn crosses(self, other: Self) -> bool {
        self.vertical != other.vertical
            && self.span[0] < other.axis
            && other.axis < self.span[1]
            && other.span[0] < self.axis
            && self.axis < other.span[1]
    }
}

impl Scene {
    /// Shares terminal approaches where the branch can keep its original other end.
    /// Routing without bundles remains available through the ordinary scene constructors.
    pub fn bundle_directions(&mut self) -> Vec<Branch> {
        self.bundle_at_pitch(MINIMUM_LANE_PITCH)
    }

    /// Shares terminal approaches while preserving readable Fit's lane spacing.
    pub fn bundle_readable_directions(&mut self) -> Vec<Branch> {
        self.bundle_at_pitch(READABLE_LANE_PITCH)
    }

    fn bundle_at_pitch(&mut self, pitch: f64) -> Vec<Branch> {
        if self.cards.len() > MAX_BUNDLE_CARDS || self.connections.len() > MAX_BUNDLE_EDGES {
            return Vec::new();
        }
        let mut groups = BTreeMap::<(u32, bool, bool), Vec<usize>>::new();
        for (index, connection) in self.connections.iter().enumerate() {
            for (at_target, id) in [
                (false, connection.edge.source),
                (true, connection.edge.target),
            ] {
                let mut points = connection.points.iter();
                let first: Vec<_> = if at_target {
                    points.rev().take(4).copied().collect()
                } else {
                    points.by_ref().take(4).copied().collect()
                };
                let [port, spine, fork, next] = first[..] else {
                    continue;
                };
                if port[1].total_cmp(&spine[1]).is_eq()
                    && spine[0].total_cmp(&fork[0]).is_eq()
                    && fork[1].total_cmp(&next[1]).is_eq()
                {
                    groups
                        .entry((id, at_target, spine[0] > port[0]))
                        .or_default()
                        .push(index);
                }
            }
        }
        let mut groups: Vec<_> = groups
            .into_iter()
            .filter(|(_, group)| group.len() > 1)
            .collect();
        groups.sort_unstable_by_key(|(key, group)| (Reverse(group.len()), *key));
        let mut assigned = vec![false; self.connections.len()];
        let mut branches = Vec::new();
        let mut remaining = MAX_COMPARISONS;
        for ((_, at_target, _), mut indices) in groups {
            indices.retain(|&index| !assigned[index]);
            if indices.len() < 2 {
                continue;
            }
            let (original, background) = partition_segments(self, &branches, &indices);
            let Some(original_crossings) =
                score(self, &original, &background, None, &mut remaining)
            else {
                break;
            };
            let trunk = self.connections[indices[0]].edge.id;
            let mut best = None;
            // Search multiple groups within the overall budget even when a
            // densely connected terminal offers many equivalent port choices.
            for &anchor in indices.iter().take(MAX_ANCHORS_PER_TRUNK) {
                if remaining == 0 {
                    break;
                }
                let replacements: Vec<_> = indices
                    .iter()
                    .map(|&index| (index, combined_path(self, index, anchor, at_target)))
                    .collect();
                let painted = trunk_segments(
                    trunk,
                    at_target,
                    replacements.iter().map(|(index, points)| {
                        (self.connections[*index].edge.id, points.as_slice())
                    }),
                );
                if let Some(crossings) =
                    score(self, &painted, &background, Some(pitch), &mut remaining)
                    && crossings <= original_crossings
                    && best.as_ref().is_none_or(|(best, _)| crossings < *best)
                {
                    best = Some((crossings, replacements));
                }
            }
            let Some((_, replacements)) = best else {
                continue;
            };
            for (index, points) in replacements {
                let connection = &mut self.connections[index];
                let exclusive = if at_target {
                    &points[..points.len() - 2]
                } else {
                    &points[2..]
                };
                connection.label_at = label_position(exclusive);
                connection.points = points;
                assigned[index] = true;
                branches.push(Branch {
                    edge: connection.edge.id,
                    trunk,
                    at_target,
                });
            }
        }
        branches.sort_unstable_by_key(|branch| branch.edge);
        branches
    }
}

fn combined_path(scene: &Scene, index: usize, anchor: usize, at_target: bool) -> Vec<Point> {
    let mut points = scene.connections[index].points.clone();
    let reference = &scene.connections[anchor].points;
    if at_target {
        points.reverse();
    }
    let (port, spine) = if at_target {
        (
            reference[reference.len() - 1],
            reference[reference.len() - 2],
        )
    } else {
        (reference[0], reference[1])
    };
    points[0] = port;
    points[1] = spine;
    points[2][0] = spine[0];
    if at_target {
        points.reverse();
    }
    points
}

type PaintedSegment = (u64, Segment);

fn route_segments(id: u64, points: &[Point]) -> impl Iterator<Item = PaintedSegment> {
    points
        .array_windows()
        .filter_map(move |&pair| Segment::new(pair).map(|segment| (id, segment)))
}

fn partition_segments(
    scene: &Scene,
    branches: &[Branch],
    excluded: &[usize],
) -> (Vec<PaintedSegment>, Vec<PaintedSegment>) {
    let memberships: BTreeMap<_, _> = branches
        .iter()
        .map(|branch| (branch.edge, branch))
        .collect();
    let mut trunks = BTreeMap::<_, Vec<_>>::new();
    let mut original = Vec::new();
    let mut segments = Vec::new();
    for (index, connection) in scene.connections.iter().enumerate() {
        let id = connection.edge.id;
        if excluded.contains(&index) {
            original.extend(route_segments(u64::from(id), &connection.points));
        } else if let Some(branch) = memberships.get(&id) {
            trunks
                .entry((branch.trunk, branch.at_target))
                .or_default()
                .push((id, connection.points.as_slice()));
        } else {
            segments.extend(route_segments(u64::from(id), &connection.points));
        }
    }
    for ((trunk, at_target), paths) in trunks {
        segments.extend(trunk_segments(trunk, at_target, paths));
    }
    (original, segments)
}

fn trunk_segments<'a>(
    trunk: u32,
    at_target: bool,
    paths: impl IntoIterator<Item = (u32, &'a [Point])>,
) -> Vec<PaintedSegment> {
    let mut segments = Vec::new();
    let mut shaft: Option<Segment> = None;
    let arm_id = u64::from(trunk) + (1_u64 << 32);
    for (index, (id, points)) in paths.into_iter().enumerate() {
        let at = |index| {
            points[if at_target {
                points.len() - 1 - index
            } else {
                index
            }]
        };
        if index == 0 {
            segments.extend(Segment::new([at(0), at(1)]).map(|part| (arm_id, part)));
        }
        if let Some(fork) = Segment::new([at(1), at(2)]) {
            let shaft = shaft.get_or_insert(fork);
            shaft.span[0] = shaft.span[0].min(fork.span[0]);
            shaft.span[1] = shaft.span[1].max(fork.span[1]);
        }
        let exclusive = if at_target {
            &points[..points.len() - 2]
        } else {
            &points[2..]
        };
        segments.extend(route_segments(u64::from(id), exclusive));
    }
    segments.extend(shaft.map(|part| (arm_id, part)));
    segments
}

fn score(
    scene: &Scene,
    segments: &[PaintedSegment],
    background: &[PaintedSegment],
    pitch: Option<f64>,
    remaining: &mut usize,
) -> Option<usize> {
    let mut crossings = 0;
    for (i, &(path, segment)) in segments.iter().enumerate() {
        if pitch.is_some()
            && scene.cards.iter().any(|card| {
                let along = usize::from(segment.vertical);
                let cross = 1 - along;
                segment.axis > card.origin[cross]
                    && segment.axis < card.origin[cross] + card.size[cross]
                    && segment.span[0] < card.origin[along] + card.size[along]
                    && card.origin[along] < segment.span[1]
            })
        {
            return None;
        }
        for &(other_path, other) in segments[i + 1..].iter().chain(background) {
            *remaining = remaining.checked_sub(1)?;
            if path != other_path {
                if pitch.is_some_and(|pitch| segment.crowds(other, pitch)) {
                    return None;
                }
                crossings += usize::from(segment.crosses(other));
            }
        }
    }
    Some(crossings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NodeInput;

    #[test]
    fn bundled_routes_cannot_cross_card_interiors_or_crowd_independent_routes() {
        let scene = Scene::fixed(
            vec![NodeInput {
                id: 0,
                rank: 0,
                ordinal: 0,
                label: String::new(),
            }],
            Vec::new(),
        )
        .unwrap();
        let [left, top] = scene.cards[0].origin;
        let crossing = Segment::new([[left - 2.0, top + 10.0], [left + 5.0, top + 10.0]]).unwrap();
        let candidate = Segment::new([[left - 22.0, top - 2.0], [left - 6.0, top - 2.0]]).unwrap();
        let crowded = Segment::new([[left - 20.0, top - 5.0], [left - 4.0, top - 5.0]]).unwrap();
        let clear = Segment::new([[left - 20.0, top - 10.0], [left - 4.0, top - 10.0]]).unwrap();
        let pitch = Some(READABLE_LANE_PITCH);
        assert_eq!(score(&scene, &[(0, crossing)], &[], pitch, &mut 8), None);
        assert_eq!(
            score(&scene, &[(0, candidate)], &[(1, crowded)], pitch, &mut 8),
            None
        );
        assert_eq!(
            score(&scene, &[(0, candidate)], &[(1, clear)], pitch, &mut 8),
            Some(0)
        );
    }

    #[test]
    fn bundling_prefers_the_anchor_with_fewer_painted_crossings() {
        let nodes = (0_u32..)
            .zip([0, 0, 0, 1, 1, 1, 2, 2])
            .map(|(id, rank)| NodeInput {
                id,
                rank,
                ordinal: id,
                label: String::new(),
            })
            .collect();
        let edges = (0_u32..)
            .zip([
                (0, 1),
                (1, 0),
                (1, 2),
                (1, 5),
                (1, 6),
                (1, 7),
                (2, 3),
                (2, 4),
                (2, 5),
                (3, 5),
                (3, 6),
                (3, 7),
                (4, 6),
                (4, 7),
                (5, 7),
            ])
            .map(|(id, (source, target))| crate::EdgeInput {
                id,
                source,
                target,
                label: String::new(),
            })
            .collect();
        let mut scene = Scene::layout_readable(nodes, edges, &BTreeMap::new()).unwrap();
        let branches = scene.bundle_readable_directions();
        let (_, painted) = partition_segments(&scene, &branches, &[]);
        assert_eq!(score(&scene, &painted, &[], None, &mut 10_000), Some(3));
    }
}
