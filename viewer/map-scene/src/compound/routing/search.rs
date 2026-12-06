use std::{
    cmp::{Ordering, Reverse},
    collections::{BTreeMap, BinaryHeap},
};

use crate::Point;

use super::{CompoundDirection, CompoundError, Rect, axis, same};

const GRID_LIMIT: usize = 120_000;
const TURN_COST: f64 = 8.0;
const SHARED_DISCOUNT: f64 = 0.25;
pub(super) const LANE_PITCH: f64 = 8.0;

#[derive(Clone, Copy)]
pub(super) struct RouteEdge {
    pub(super) direction: CompoundDirection,
    pub(super) feedback: bool,
}

#[derive(Clone, Copy)]
struct Lane {
    span: [f64; 2],
    forward: bool,
    edge: Option<RouteEdge>,
}

type PortOwners = BTreeMap<u64, BTreeMap<u64, Vec<u32>>>;

#[derive(Clone)]
pub(super) struct Compartment {
    frame: Rect,
    obstacles: Vec<Rect>,
    lanes: [BTreeMap<u64, Vec<Lane>>; 2],
    ports: [PortOwners; 2],
}

impl Compartment {
    pub(super) fn new(frame: Rect, obstacles: Vec<Rect>) -> Self {
        Self {
            frame,
            obstacles,
            lanes: [BTreeMap::new(), BTreeMap::new()],
            ports: [BTreeMap::new(), BTreeMap::new()],
        }
    }

    pub(super) fn reserve(&mut self, a: Point, b: Point) {
        self.claim(a, b, None);
    }

    fn claim(&mut self, a: Point, b: Point, edge: Option<RouteEdge>) {
        if let Some(run) = axis(a, b) {
            let span = ends(a[run], b[run]);
            self.lanes[run]
                .entry(coordinate(a[1 - run]))
                .or_default()
                .push(Lane {
                    span,
                    forward: a[run] < b[run],
                    edge,
                });
        }
    }

    pub(super) fn protect(&mut self, edge: u32, point: Point) {
        for run in 0..2 {
            self.ports[run]
                .entry(coordinate(point[1 - run]))
                .or_default()
                .entry(coordinate(point[run]))
                .or_default()
                .push(edge);
        }
    }

    pub(super) fn connect(
        &mut self,
        edge: RouteEdge,
        from: Point,
        to: Point,
        path: &mut Vec<Point>,
    ) -> Result<(), CompoundError> {
        if same(from, to) {
            return Ok(());
        }
        let mut axes = [
            vec![self.frame.min[0], from[0], to[0], self.frame.max[0]],
            vec![self.frame.min[1], from[1], to[1], self.frame.max[1]],
        ];
        for (i, values) in axes.iter_mut().enumerate() {
            let mut faces = vec![self.frame.min[i], self.frame.max[i]];
            for rect in &self.obstacles {
                faces.extend([rect.min[i], rect.max[i]]);
            }
            faces.sort_unstable_by(f64::total_cmp);
            faces.dedup_by(|a, b| a.total_cmp(b).is_eq());
            values.extend(
                faces
                    .array_windows()
                    .filter_map(|&[a, b]| (b - a > 6.0).then_some(f64::midpoint(a, b))),
            );
            values.extend(faces);
            let base = values.clone();
            for c in base {
                values.extend([c - LANE_PITCH, c + LANE_PITCH]);
            }
            values.extend(self.lanes[1 - i].keys().flat_map(|&key| {
                let at = ordinate(key);
                [at - LANE_PITCH, at, at + LANE_PITCH]
            }));
            values.retain(|&v| (self.frame.min[i]..=self.frame.max[i]).contains(&v));
            values.sort_unstable_by(f64::total_cmp);
            values.dedup_by(|a, b| a.total_cmp(b).is_eq());
        }
        let quick = self.simple_path(edge, from, to, &axes);
        let route = if let Some(points) = quick.as_ref().filter(|points| {
            points
                .array_windows()
                .map(|&[a, b]| distance(a, b))
                .sum::<f64>()
                <= distance(from, to) + 2.0 * TURN_COST
        }) {
            points.clone()
        } else {
            match self.search(edge, from, to, &axes) {
                Ok(Some(points)) => points,
                Ok(None) => quick.ok_or(CompoundError::Unroutable {
                    edge: edge.direction.id,
                })?,
                Err(error) => quick.ok_or(error)?,
            }
        };
        for &[a, b] in route.array_windows() {
            self.claim(a, b, Some(edge));
        }
        path.extend(route.into_iter().skip(1));
        Ok(())
    }

    fn simple_path(
        &self,
        edge: RouteEdge,
        from: Point,
        to: Point,
        axes: &[Vec<f64>; 2],
    ) -> Option<Vec<Point>> {
        let mut best = None::<(Cost, f64, Vec<Point>)>;
        for (run, coords) in axes.iter().enumerate() {
            for &at in coords {
                let mut first = from;
                let mut last = to;
                first[run] = at;
                last[run] = at;
                let candidate = [from, first, last, to];
                if !candidate
                    .array_windows()
                    .all(|&[a, b]| self.clear(edge, a, b))
                {
                    continue;
                }
                let mut points = candidate.to_vec();
                points.dedup_by(|a, b| same(*a, *b));
                let length = points
                    .array_windows()
                    .map(|&[a, b]| self.run_cost(edge, a, b))
                    .sum();
                let cost = Cost {
                    turns: u32::try_from(points.len().saturating_sub(2)).unwrap(),
                    length,
                };
                let offset = (at - f64::midpoint(from[run], to[run])).abs();
                if best
                    .as_ref()
                    .is_none_or(|(old, distance, _)| (cost, offset) < (*old, *distance))
                {
                    best = Some((cost, offset, points));
                }
            }
        }
        best.map(|(_, _, points)| points)
    }

    fn clear(&self, edge: RouteEdge, a: Point, b: Point) -> bool {
        let Some(run) = axis(a, b) else { return false };
        if same(a, b) {
            return true;
        }
        let [low, high] = ends(a[run], b[run]);
        let cross = 1 - run;
        let at = a[cross];
        if self.obstacles.iter().any(|rect| {
            rect.min[cross] < at
                && at < rect.max[cross]
                && rect.min[run] < high
                && low < rect.max[run]
        }) {
            return false;
        }
        let channel = coordinate(at);
        if self.ports[run].get(&channel).is_some_and(|tips| {
            tips.range(coordinate(low)..=coordinate(high))
                .any(|(_, owners)| !owners.contains(&edge.direction.id))
        }) {
            return false;
        }
        self.lanes[run]
            .range(coordinate(at - LANE_PITCH)..=coordinate(at + LANE_PITCH))
            .all(|(&track, claims)| {
                (ordinate(track) - at).abs() >= LANE_PITCH - 1e-8
                    || claims.iter().all(|lane| {
                        let [lo, hi] = lane.span;
                        high <= lo
                            || hi <= low
                            || (track != channel && lane.edge.is_none())
                            || (track == channel && compatible(edge, lane, a[run] < b[run]))
                    })
            })
    }

    fn run_cost(&self, edge: RouteEdge, a: Point, b: Point) -> f64 {
        let length = distance(a, b);
        let Some(run) = axis(a, b) else {
            return length;
        };
        let [lo, hi] = ends(a[run], b[run]);
        let shared = self.lanes[run]
            .get(&coordinate(a[1 - run]))
            .into_iter()
            .flatten()
            .filter(|lane| compatible(edge, lane, a[run] < b[run]))
            .map(|lane| (hi.min(lane.span[1]) - lo.max(lane.span[0])).max(0.0))
            .fold(0.0, f64::max);
        length - SHARED_DISCOUNT * shared
    }

    fn search(
        &self,
        edge: RouteEdge,
        from: Point,
        to: Point,
        axes: &[Vec<f64>; 2],
    ) -> Result<Option<Vec<Point>>, CompoundError> {
        let [xs, ys] = axes;
        let width = xs.len();
        let height = ys.len();
        let size = width
            .checked_mul(height)
            .filter(|&n| n <= GRID_LIMIT)
            .ok_or(CompoundError::Capacity("routing grid"))?;
        let point = |vertex: usize| [xs[vertex % width], ys[vertex / width]];
        let vertex = |p: Point| -> Option<usize> {
            let x = xs.binary_search_by(|v| v.total_cmp(&p[0])).ok()?;
            let y = ys.binary_search_by(|v| v.total_cmp(&p[1])).ok()?;
            Some(y * width + x)
        };
        let (Some(start), Some(end)) = (vertex(from), vertex(to)) else {
            return Ok(None);
        };
        // Even a wholly shared remainder costs at least this much before turns.
        let estimate = |vertex, cost: Cost| Cost {
            length: cost.length + (1.0 - SHARED_DISCOUNT) * distance(point(vertex), to),
            ..cost
        };
        let mut states = vec![None; size * 2];
        let mut queue = BinaryHeap::new();
        let initial = Cost {
            turns: 0,
            length: 0.0,
        };
        for arrival in 0..2 {
            let state = start * 2 + arrival;
            states[state] = Some((initial, state));
            queue.push(Reverse((estimate(start, initial), initial, state)));
        }
        while let Some(Reverse((_, cost, state))) = queue.pop() {
            if states[state].is_some_and(|(existing, _)| existing != cost) {
                continue;
            }
            let v = state / 2;
            if v == end {
                let mut result = vec![point(v)];
                let mut cursor = state;
                while let Some((_, previous)) = states[cursor] {
                    if previous == cursor {
                        result.reverse();
                        return Ok(Some(result));
                    }
                    result.push(point(previous / 2));
                    cursor = previous;
                }
                unreachable!("each visiting state has a predecessor");
            }
            let col = v % width;
            let row = v / width;
            let adjacents = [
                (col > 0).then(|| (v - 1, 0)),
                (col + 1 < width).then_some((v + 1, 0)),
                (row > 0).then(|| (v - width, 1)),
                (row + 1 < height).then_some((v + width, 1)),
            ];
            for (next, run) in adjacents.into_iter().flatten() {
                let a = point(v);
                let b = point(next);
                if !self.clear(edge, a, b) {
                    continue;
                }
                let to_state = next * 2 + run;
                let next_cost = Cost {
                    turns: cost.turns + u32::from(state % 2 != run),
                    length: cost.length + self.run_cost(edge, a, b),
                };
                if states[to_state].is_none_or(|(old, _)| next_cost < old) {
                    states[to_state] = Some((next_cost, state));
                    queue.push(Reverse((estimate(next, next_cost), next_cost, to_state)));
                }
            }
        }
        Ok(None)
    }
}

fn compatible(edge: RouteEdge, lane: &Lane, forward: bool) -> bool {
    lane.forward == forward
        && lane.edge.is_some_and(|with| {
            with.feedback == edge.feedback
                && with.direction.style_group == edge.direction.style_group
        })
}

fn coordinate(value: f64) -> u64 {
    let bits = (value + 0.0).to_bits();
    let sign = 1_u64 << 63;
    if bits & sign == 0 { bits ^ sign } else { !bits }
}

fn ordinate(key: u64) -> f64 {
    let sign = 1_u64 << 63;
    f64::from_bits(if key & sign == 0 { !key } else { key ^ sign })
}

fn ends(a: f64, b: f64) -> [f64; 2] {
    [a.min(b), a.max(b)]
}

fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).abs() + (a[1] - b[1]).abs()
}

#[derive(Clone, Copy)]
struct Cost {
    turns: u32,
    length: f64,
}

impl PartialEq for Cost {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Cost {}

impl PartialOrd for Cost {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Cost {
    fn cmp(&self, other: &Self) -> Ordering {
        let value = |cost: &Self| cost.length + TURN_COST * f64::from(cost.turns);
        value(self)
            .total_cmp(&value(other))
            .then_with(|| self.turns.cmp(&other.turns))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EDGE: RouteEdge = RouteEdge {
        direction: CompoundDirection {
            id: 1,
            from: 2,
            to: 3,
            count: 1,
            style_group: 0,
        },
        feedback: false,
    };

    #[test]
    fn clearance_search_gets_through_alternating_walls() {
        let frame = Rect::at([0.0, 0.0], [100.0, 100.0]);
        let walls = vec![
            Rect::at([20.0, -5.0], [20.0, 80.0]),
            Rect::at([60.0, 25.0], [20.0, 80.0]),
        ];
        let from = [10.0, 50.0];
        let to = [90.0, 50.0];
        let mut room = Compartment::new(frame, walls);
        let mut path = vec![from];
        room.connect(EDGE, from, to, &mut path).unwrap();
        let mut runs = path
            .array_windows::<2>()
            .map(|&[a, b]| axis(a, b).unwrap())
            .collect::<Vec<_>>();
        runs.dedup();
        assert_eq!(runs.len(), 5);
        assert_eq!(path.last(), Some(&to));
        assert!(path.iter().any(|p| p[1] >= 75.0));
        assert!(path.iter().any(|p| p[1] <= 25.0));
    }

    #[test]
    fn bends_between_layers_beat_a_long_perimeter_route() {
        let mut room = Compartment::new(
            Rect::at([-8.0, 0.0], [116.0, 100.0]),
            vec![
                Rect::at([0.0, 25.0], [56.0, 20.0]),
                Rect::at([44.0, 55.0], [56.0, 20.0]),
            ],
        );
        let from = [30.0, 10.0];
        let to = [70.0, 90.0];
        let mut route = vec![from];
        room.connect(EDGE, from, to, &mut route).unwrap();
        assert_eq!(route.last(), Some(&to));
        assert!(route.iter().all(|point| (30.0..=70.0).contains(&point[0])));
    }

    #[test]
    fn search_prefers_the_cheaper_shared_detour_and_breaks_ties_consistently() {
        let mut room = Compartment::new(
            Rect::at([0.0, 0.0], [60.0, 60.0]),
            vec![Rect::at([20.0, 21.0], [20.0, 18.0])],
        );
        let axes = std::array::from_fn(|_| vec![0.0, 10.0, 20.0, 30.0, 40.0, 50.0, 60.0]);
        let (from, to) = ([0.0, 30.0], [60.0, 30.0]);
        let route = |room: &Compartment| room.search(EDGE, from, to, &axes).unwrap().unwrap();
        let first = route(&room);
        assert_eq!(first, route(&room));
        assert!(
            first
                .iter()
                .any(|p| same(*p, [30.0, 20.0]) || same(*p, [30.0, 40.0]))
        );

        room.claim([0.0, 40.0], [60.0, 40.0], Some(EDGE));
        let shared = route(&room);
        assert_eq!(shared[1], [0.0, 40.0]);
        assert_eq!(shared[shared.len() - 2], [60.0, 40.0]);
        assert!(shared.array_windows().all(|&[a, b]| room.clear(EDGE, a, b)));
        let cost: f64 = shared
            .array_windows()
            .map(|&[a, b]| room.run_cost(EDGE, a, b))
            .sum();
        assert!((cost - 65.0).abs() < f64::EPSILON);
    }

    #[test]
    fn independent_compatible_edges_reuse_a_track_and_other_styles_keep_clearance() {
        let mut room = Compartment::new(Rect::at([0.0, 0.0], [100.0, 100.0]), vec![]);
        let mut trunk = vec![[10.0, 40.0]];
        room.connect(EDGE, [10.0, 40.0], [90.0, 40.0], &mut trunk)
            .unwrap();
        let other = RouteEdge {
            direction: CompoundDirection {
                id: 2,
                from: 4,
                to: 5,
                ..EDGE.direction
            },
            ..EDGE
        };
        let mut shared = vec![[20.0, 40.0]];
        room.connect(other, [20.0, 40.0], [70.0, 40.0], &mut shared)
            .unwrap();
        assert_eq!(shared, [[20.0, 40.0], [70.0, 40.0]]);
        let distinct = RouteEdge {
            direction: CompoundDirection {
                id: 3,
                style_group: 1,
                ..other.direction
            },
            ..other
        };
        let mut separated = vec![[20.0, 44.0]];
        room.connect(distinct, [20.0, 44.0], [70.0, 44.0], &mut separated)
            .unwrap();
        assert!(separated.iter().any(|point| point[1] >= 48.0));
    }
}
