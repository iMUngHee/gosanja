use std::{cmp::Reverse, collections::BTreeMap};

use crate::{MINIMUM_LANE_PITCH, Point, READABLE_LANE_PITCH, Scene, layout::label_position};

const MAX_BUNDLE_CARDS: usize = 64;
const MAX_BUNDLE_EDGES: usize = 256;
const MAX_COMPARISONS: usize = 720_000;
const MAX_ANCHORS_PER_TRUNK: usize = 4;
const MAX_DEPARTURE_COMPARISONS: usize = 720_000;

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
        self.bundle_at_pitch(MINIMUM_LANE_PITCH, false)
    }

    /// Shares terminal approaches while preserving readable Fit's lane spacing.
    pub fn bundle_readable_directions(&mut self) -> Vec<Branch> {
        self.bundle_at_pitch(READABLE_LANE_PITCH, false)
    }

    pub(crate) fn bundle_readable_sources(&mut self) -> Vec<Branch> {
        self.bundle_at_pitch(READABLE_LANE_PITCH, true)
    }

    pub(crate) fn extend_downward_trunks(&mut self, branches: &[Branch]) {
        let mut groups = BTreeMap::<u32, Vec<usize>>::new();
        for branch in branches.iter().filter(|branch| !branch.at_target) {
            let index = self
                .connections
                .binary_search_by_key(&branch.edge, |edge| edge.edge.id);
            if let Ok(index) = index {
                groups.entry(branch.trunk).or_default().push(index);
            }
        }
        let mut remaining = MAX_DEPARTURE_COMPARISONS;
        for (trunk, group) in groups {
            if remaining == 0 {
                break;
            }
            let (_, background) = partition_segments(self, branches, &group);
            let current = trunk_segments(
                trunk,
                false,
                group.iter().map(|&index| {
                    let connection = &self.connections[index];
                    (connection.edge.id, connection.points.as_slice())
                }),
            );
            let Some(baseline) = score(self, &current, &background, None, &mut remaining) else {
                break;
            };
            let departures: Vec<_> = group
                .iter()
                .filter_map(|&index| {
                    downward_leg(&self.connections[index].points)
                        .map(|(start, end)| (index, start, end))
                })
                .collect();
            let mut best = None;
            for &(_, start, end) in &departures {
                let mut nearby: Vec<_> = departures
                    .iter()
                    .filter(|(_, other, finish)| {
                        start[1].total_cmp(&other[1]).is_eq()
                            && (start[0] - other[0]).abs() <= 10.0 * READABLE_LANE_PITCH
                            && finish[1] <= end[1]
                    })
                    .collect();
                if nearby.len() < 2 || remaining == 0 {
                    continue;
                }
                nearby.sort_unstable_by(|a, b| {
                    (a.1[0] - start[0])
                        .abs()
                        .total_cmp(&(b.1[0] - start[0]).abs())
                });
                for count in [nearby.len(), nearby.len().min(3)] {
                    let revisions: BTreeMap<_, _> = nearby[..count]
                        .iter()
                        .map(|&&(index, _, _)| {
                            let mut points = self.connections[index].points.clone();
                            points[2][0] = start[0];
                            points[3][0] = start[0];
                            (index, points)
                        })
                        .collect();
                    let painted = trunk_segments(
                        trunk,
                        false,
                        group.iter().map(|&index| {
                            let connection = &self.connections[index];
                            let points = revisions.get(&index).unwrap_or(&connection.points);
                            (connection.edge.id, points.as_slice())
                        }),
                    );
                    if let Some(crossings) = score(
                        self,
                        &painted,
                        &background,
                        Some(READABLE_LANE_PITCH),
                        &mut remaining,
                    ) && crossings <= baseline
                        && best
                            .as_ref()
                            .is_none_or(|(previous, _)| (Reverse(count), crossings) < *previous)
                    {
                        best = Some(((Reverse(count), crossings), revisions));
                    }
                }
            }
            if let Some((_, revisions)) = best {
                for (index, points) in revisions {
                    self.connections[index].points = points;
                }
            }
        }
    }

    fn bundle_at_pitch(&mut self, pitch: f64, source_first: bool) -> Vec<Branch> {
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
        groups.sort_unstable_by_key(|(key, group)| {
            (source_first && key.1, Reverse(group.len()), *key)
        });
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

fn downward_leg(points: &[Point]) -> Option<(Point, Point)> {
    let &[port, spine, start, end, _, ..] = points else {
        return None;
    };
    (port[0].total_cmp(&spine[0]).is_eq()
        && start[0].total_cmp(&end[0]).is_eq()
        && start[1] < end[1])
        .then_some((start, end))
}

fn trunk_segments<'a>(
    trunk: u32,
    at_target: bool,
    paths: impl IntoIterator<Item = (u32, &'a [Point])>,
) -> Vec<PaintedSegment> {
    let mut segments = Vec::new();
    let mut shaft: Option<Segment> = None;
    let mut departures = BTreeMap::<_, (u32, Segment)>::new();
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
        } else if let Some((start, end)) = downward_leg(points) {
            let key = (start[0].to_bits(), start[1].to_bits());
            let departure = departures.entry(key).or_insert((
                id,
                Segment {
                    vertical: true,
                    axis: start[0],
                    span: [start[1], end[1]],
                },
            ));
            departure.1.span[1] = departure.1.span[1].max(end[1]);
            &points[3..]
        } else {
            &points[2..]
        };
        segments.extend(route_segments(u64::from(id), exclusive));
    }
    segments.extend(shaft.map(|part| (arm_id, part)));
    segments.extend(
        departures
            .into_values()
            .map(|(id, leg)| (u64::from(id), leg)),
    );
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
