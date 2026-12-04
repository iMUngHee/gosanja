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
                if let Some(crossings) =
                    score(self, &replacements, at_target, pitch, &mut remaining)
                    && best.as_ref().is_none_or(|(best, _)| crossings < *best)
                {
                    best = Some((crossings, replacements));
                }
            }
            let Some((_, replacements)) = best else {
                continue;
            };
            let trunk = self.connections[indices[0]].edge.id;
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

fn score(
    scene: &Scene,
    paths: &[(usize, Vec<Point>)],
    at_target: bool,
    pitch: f64,
    remaining: &mut usize,
) -> Option<usize> {
    let contains = |index| paths.iter().any(|(member, _)| *member == index);
    let mut segments = Vec::new();
    let mut trunk = None;
    for (_, points) in paths {
        let at = |index| {
            points[if at_target {
                points.len() - 1 - index
            } else {
                index
            }]
        };
        if segments.is_empty() {
            segments.extend(Segment::new([at(0), at(1)]));
        }
        if let Some(fork) = Segment::new([at(1), at(2)]) {
            let shaft: &mut Segment = trunk.get_or_insert(fork);
            shaft.span[0] = shaft.span[0].min(fork.span[0]);
            shaft.span[1] = shaft.span[1].max(fork.span[1]);
        }
        let exclusive = if at_target {
            &points[..points.len() - 2]
        } else {
            &points[2..]
        };
        segments.extend(
            exclusive
                .array_windows()
                .filter_map(|&pair| Segment::new(pair)),
        );
    }
    segments.extend(trunk);
    let mut crossings = 0;
    for (i, &segment) in segments.iter().enumerate() {
        if scene.cards.iter().any(|card| {
            let along = usize::from(segment.vertical);
            let cross = 1 - along;
            segment.axis > card.origin[cross]
                && segment.axis < card.origin[cross] + card.size[cross]
                && segment.span[0] < card.origin[along] + card.size[along]
                && card.origin[along] < segment.span[1]
        }) {
            return None;
        }
        for &other in &segments[i + 1..] {
            *remaining = remaining.checked_sub(1)?;
            if segment.crowds(other, pitch) {
                return None;
            }
            crossings += usize::from(segment.crosses(other));
        }
        for (index, connection) in scene.connections.iter().enumerate() {
            if contains(index) {
                continue;
            }
            for other in connection
                .points
                .array_windows()
                .filter_map(|&pair| Segment::new(pair))
            {
                *remaining = remaining.checked_sub(1)?;
                if segment.crowds(other, pitch) {
                    return None;
                }
                crossings += usize::from(segment.crosses(other));
            }
        }
    }
    Some(crossings)
}
