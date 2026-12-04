use std::collections::BTreeMap;

use crate::{
    Connection, Point, Scene,
    layout::{CARD_HEIGHT, CARD_WIDTH, channel, column_x, label_position},
};

#[derive(Clone, Copy)]
pub(crate) struct Vertex {
    pub(crate) rank: u32,
    pub(crate) previous_rank: Option<u32>,
    pub(crate) origin: Point,
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Channel {
    Before(u32),
    After(u32),
}

#[derive(Clone, Copy)]
struct Port {
    point: Point,
    left_of_lane: bool,
}

struct Leg {
    edge: usize,
    step: usize,
    ports: [Port; 2],
}

pub(crate) fn route(
    scene: &mut Scene,
    paths: &[Vec<usize>],
    vertices: &[Vertex],
    flipped: &[bool],
    ring_arcs: &BTreeMap<usize, bool>,
) {
    let real = scene.cards.len();
    let mut same_rank_right = arc_sides(paths, vertices, ring_arcs);
    for (side, &flip) in same_rank_right.iter_mut().zip(flipped) {
        *side ^= flip;
    }
    let mut offsets = vec![[0.0; 2]; paths.len()];
    let mut sides = vec![Vec::new(); real * 2];
    for (index, path) in paths.iter().enumerate() {
        let ends = [
            (path[0], path[1]),
            (path[path.len() - 1], path[path.len() - 2]),
        ];
        for (end, (vertex, other)) in ends.into_iter().enumerate() {
            let side = usize::from(on_right(vertices, vertex, other, same_rank_right[index]));
            sides[vertex * 2 + side].push((vertices[other].origin[1], index, end));
        }
    }
    for side in &mut sides {
        side.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        let pitch = (CARD_HEIGHT - 8.0) * lane_fraction(side.len());
        for (slot, &(_, index, end)) in (1_u32..).zip(side.iter()) {
            offsets[index][end] = 4.0 + f64::from(slot) * pitch;
        }
    }

    let mut lanes = BTreeMap::<Channel, Vec<Leg>>::new();
    let mut segments = Vec::with_capacity(paths.len());
    for (edge, path) in paths.iter().enumerate() {
        segments.push(vec![[[0.0; 2]; 4]; path.len() - 1]);
        for (step, pair) in path.windows(2).enumerate() {
            let port = |at: usize| {
                let id = pair[at];
                let other = pair[1 - at];
                let vertex = vertices[id];
                let left_of_lane = on_right(vertices, id, other, same_rank_right[edge]);
                let point = if id < real {
                    let [x, y] = vertex.origin;
                    [
                        x + if left_of_lane { CARD_WIDTH } else { 0.0 },
                        y + offsets[edge][at],
                    ]
                } else {
                    vertex.origin
                };
                Port {
                    point,
                    left_of_lane,
                }
            };
            let low = vertices[pair[0]].rank.min(vertices[pair[1]].rank);
            let channel =
                if vertices[pair[0]].rank == vertices[pair[1]].rank && !same_rank_right[edge] {
                    vertices[pair[0]]
                        .previous_rank
                        .map_or(Channel::Before(low), Channel::After)
                } else {
                    Channel::After(low)
                };
            lanes.entry(channel).or_default().push(Leg {
                edge,
                step,
                ports: [port(0), port(1)],
            });
        }
    }

    for (boundary, legs) in lanes {
        let fraction = lane_fraction(legs.len());
        for (slot, leg) in (1_u32..).zip(ordered_lanes(legs)) {
            let offset = f64::from(slot) * fraction;
            let x = match boundary {
                Channel::After(rank) => channel(rank, offset),
                Channel::Before(rank) => column_x(rank) - 12.0 + offset * 10.0,
            };
            let [a, b] = leg.ports.map(|port| port.point);
            segments[leg.edge][leg.step] = [a, [x, a[1]], [x, b[1]], b];
        }
    }

    for (
        Connection {
            points, label_at, ..
        },
        segments,
    ) in scene.connections.iter_mut().zip(segments)
    {
        *points = segments.into_iter().flatten().collect();
        points.dedup();
        *label_at = label_position(points);
    }
}

fn on_right(vertices: &[Vertex], point: usize, other: usize, same_rank_right: bool) -> bool {
    match vertices[point].rank.cmp(&vertices[other].rank) {
        std::cmp::Ordering::Less => true,
        std::cmp::Ordering::Greater => false,
        std::cmp::Ordering::Equal => same_rank_right,
    }
}

fn arc_sides(
    paths: &[Vec<usize>],
    vertices: &[Vertex],
    ring_arcs: &BTreeMap<usize, bool>,
) -> Vec<bool> {
    let mut endpoints = BTreeMap::<u32, [Vec<f64>; 2]>::new();
    let mut arcs = BTreeMap::<u32, Vec<(usize, f64, f64)>>::new();
    for (edge, path) in paths.iter().enumerate() {
        for pair in path.windows(2) {
            let a = vertices[pair[0]];
            let b = vertices[pair[1]];
            let y = a.origin[1];
            let other_y = b.origin[1];
            if a.rank == b.rank {
                arcs.entry(a.rank)
                    .or_default()
                    .push((edge, y.min(other_y), y.max(other_y)));
            } else {
                endpoints.entry(a.rank).or_default()[usize::from(a.rank < b.rank)].push(y);
                endpoints.entry(b.rank).or_default()[usize::from(b.rank < a.rank)].push(other_y);
            }
        }
    }
    let mut right = vec![true; paths.len()];
    for (rank, mut arcs) in arcs {
        arcs.sort_unstable_by(|a, b| (b.2 - b.1).total_cmp(&(a.2 - a.1)).then(a.0.cmp(&b.0)));
        let mut assigned = [Vec::<(f64, f64)>::new(), Vec::new()];
        let columns = endpoints.get(&rank);
        for (edge, low, high) in arcs {
            let cost = |side: usize| {
                let crossings = assigned[side].iter().filter(|&&(a, b)| {
                    (low < a && a < high && high < b) || (a < low && low < b && b < high)
                });
                let entries = columns.into_iter().flat_map(|cols| &cols[side]);
                crossings.count() * 2 + entries.filter(|&&y| low < y && y < high).count()
            };
            let side = usize::from(
                ring_arcs
                    .get(&edge)
                    .copied()
                    .unwrap_or_else(|| cost(1) <= cost(0)),
            );
            right[edge] = side == 1;
            assigned[side].push((low, high));
        }
    }
    right
}

pub(crate) fn lane_fraction(count: usize) -> f64 {
    1.0 / (f64::from(u32::try_from(count).expect("the routing budget bounds lane count")) + 1.0)
}

fn ordered_lanes(mut legs: Vec<Leg>) -> Vec<Leg> {
    legs.sort_unstable_by(|a, b| {
        let length = |leg: &Leg| (leg.ports[0].point[1] - leg.ports[1].point[1]).abs();
        length(a).total_cmp(&length(b)).then(a.edge.cmp(&b.edge))
    });
    let mut ordered = Vec::with_capacity(legs.len());
    for leg in legs {
        let position = insertion(&ordered, &leg, ordered.len());
        ordered.insert(position, leg);
    }
    for slot in (0..ordered.len()).rev() {
        let leg = ordered.remove(slot);
        let position = insertion(&ordered, &leg, slot);
        ordered.insert(position, leg);
    }
    ordered
}

fn insertion(ordered: &[Leg], leg: &Leg, preferred: usize) -> usize {
    let (mut best, mut delta, mut position) = (0, 0, 0);
    let mut preferred_delta = 0;
    for (index, other) in ordered.iter().enumerate() {
        delta += crossings(other, leg) - crossings(leg, other);
        if delta <= best {
            position = index + 1;
            best = delta;
        }
        if index + 1 == preferred {
            preferred_delta = delta;
        }
    }
    if preferred_delta == best {
        preferred
    } else {
        position
    }
}

// Each horizontal port segment can cross only lanes on the side it faces.
fn crossings(left: &Leg, right: &Leg) -> i32 {
    let count = |vertical: &Leg, horizontal: &Leg, from_left| {
        let [a, b] = vertical.ports.map(|port| port.point[1]);
        horizontal
            .ports
            .iter()
            .map(|port| {
                i32::from(
                    port.left_of_lane == from_left
                        && a.min(b) < port.point[1]
                        && port.point[1] < a.max(b),
                )
            })
            .sum::<i32>()
    };
    count(left, right, true) + count(right, left, false)
}
