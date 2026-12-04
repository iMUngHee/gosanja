use std::{cmp::Reverse, collections::BinaryHeap};

use crate::{MINIMUM_LANE_PITCH, Point, Scene, layout::label_position};

struct Segment {
    axis: f64,
    start: f64,
    end: f64,
    edge: usize,
    point: usize,
}

pub(crate) fn expand(scene: &mut Scene) {
    expand_at_pitch(scene, MINIMUM_LANE_PITCH);
}

pub(crate) fn expand_at_pitch(scene: &mut Scene, pitch: f64) {
    if scene.connections.len() < 2 {
        return;
    }
    for edge in &mut scene.connections {
        edge.points.dedup();
        let mut written = 0;
        for next in 0..edge.points.len() {
            let point = edge.points[next];
            if written >= 2 && continues(edge.points[written - 2], edge.points[written - 1], point)
            {
                edge.points[written - 1] = point;
            } else {
                edge.points[written] = point;
                written += 1;
            }
        }
        edge.points.truncate(written);
    }

    for axis in [0, 1] {
        expand_axis(scene, axis, pitch);
    }
    for edge in &mut scene.connections {
        edge.label_at = label_position(&edge.points);
    }
}

fn continues(a: Point, b: Point, c: Point) -> bool {
    (a[0].total_cmp(&b[0]).is_eq() && b[0].total_cmp(&c[0]).is_eq())
        || (a[1].total_cmp(&b[1]).is_eq() && b[1].total_cmp(&c[1]).is_eq())
}

fn expand_axis(scene: &mut Scene, axis: usize, pitch: f64) {
    let mut cuts = Vec::new();
    let mut segments = Vec::new();
    for (edge, connection) in scene.connections.iter().enumerate() {
        cuts.extend(connection.points.iter().map(|point| point[axis]));
        for (point, [a, b]) in connection.points.array_windows().enumerate() {
            if a[axis].total_cmp(&b[axis]).is_eq() {
                segments.push(Segment {
                    axis: a[axis],
                    start: a[1 - axis].min(b[1 - axis]),
                    end: a[1 - axis].max(b[1 - axis]),
                    edge,
                    point,
                });
            }
        }
    }
    for card in &scene.cards {
        cuts.extend([card.origin[axis], card.origin[axis] + card.size[axis]]);
    }
    cuts.sort_unstable_by(f64::total_cmp);
    cuts.dedup();
    segments.sort_unstable_by(|a, b| {
        a.axis
            .total_cmp(&b.axis)
            .then(a.start.total_cmp(&b.start))
            .then(a.edge.cmp(&b.edge))
            .then(a.point.cmp(&b.point))
    });

    let mut position = cuts[0];
    let mut old = cuts[0];
    let mut mapped = Vec::with_capacity(cuts.len());
    let mut tracks = Vec::with_capacity(segments.len());
    let mut live = BinaryHeap::<Reverse<(u64, u32)>>::new();
    let mut released = BinaryHeap::<Reverse<u32>>::new();
    let mut remaining = segments.iter().peekable();
    for &cut in &cuts {
        if !mapped.is_empty() {
            position += (cut - old).max(pitch);
        }
        mapped.push(position);
        old = cut;
        live.clear();
        released.clear();
        let mut count = 0;
        while remaining
            .peek()
            .is_some_and(|segment| segment.axis.total_cmp(&cut).is_eq())
        {
            let segment = remaining.next().expect("the next segment has this axis");
            let start = coordinate_key(segment.start);
            // Touching ranges get separate lanes too: their endpoints can move
            // onto different tracks on the perpendicular axis.
            while live.peek().is_some_and(|Reverse((end, _))| *end < start) {
                let Reverse((_, slot)) = live.pop().expect("a live track just ended");
                released.push(Reverse(slot));
            }
            let slot = released.pop().map_or_else(
                || {
                    let slot = count;
                    count += 1;
                    slot
                },
                |Reverse(slot)| slot,
            );
            live.push(Reverse((coordinate_key(segment.end), slot)));
            tracks.push((segment, position + f64::from(slot) * pitch));
        }
        position += f64::from(count.saturating_sub(1)) * pitch;
    }

    let lookup = |coordinate: f64| {
        mapped[cuts
            .binary_search_by(|cut| cut.total_cmp(&coordinate))
            .expect("recorded cut")]
    };
    for card in &mut scene.cards {
        let start = lookup(card.origin[axis]);
        let end = lookup(card.origin[axis] + card.size[axis]);
        card.origin[axis] = start;
        card.size[axis] = end - start;
    }
    for edge in &mut scene.connections {
        for point in &mut edge.points {
            point[axis] = lookup(point[axis]);
        }
    }
    for (segment, position) in tracks {
        let points = &mut scene.connections[segment.edge].points;
        points[segment.point][axis] = position;
        points[segment.point + 1][axis] = position;
    }
}

// Monotone representation of finite coordinates for the track-end heap.
fn coordinate_key(value: f64) -> u64 {
    let bits = value.to_bits();
    if value.is_sign_negative() {
        !bits
    } else {
        bits ^ (1 << 63)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Connection, EdgeInput};

    #[test]
    fn overlapping_segments_on_the_same_axis_get_distinct_tracks() {
        let connection = |id, start, end| Connection {
            edge: EdgeInput {
                id,
                source: id * 2,
                target: id * 2 + 1,
                label: String::new(),
            },
            points: vec![[10.0, start], [10.0, end]],
            label_at: [0.0; 2],
        };
        let mut scene = Scene {
            cards: Vec::new(),
            connections: vec![connection(0, 0.0, 12.0), connection(1, 8.0, 20.0)],
            indices: std::collections::BTreeMap::new(),
            uses_fixed_order: true,
        };

        expand(&mut scene);

        assert_eq!(scene.connections[0].points, [[10.0, 0.0], [10.0, 12.0]]);
        assert_eq!(scene.connections[1].points, [[14.0, 8.0], [14.0, 20.0]]);
    }
}
