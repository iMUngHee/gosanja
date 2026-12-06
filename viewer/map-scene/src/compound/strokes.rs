use std::collections::BTreeMap;

use crate::Point;

use super::{LabelSize, Rect, add, routing::RoutedDirection, sub};

/// A line or quadratic arc, with the real directed IDs using that paint.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "transport", derive(serde::Serialize, serde::Deserialize))]
pub struct Stroke {
    pub from: Point,
    pub to: Point,
    pub control: Option<Point>,
    pub style_group: u32,
    pub feedback: bool,
    pub members: Vec<u32>,
}

/// One arrow for a physical arrival, possibly shared by several directions.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "transport", derive(serde::Serialize, serde::Deserialize))]
pub struct Arrival {
    pub target: u32,
    pub tip: Point,
    pub direction: Point,
    pub style_group: u32,
    pub feedback: bool,
    pub members: Vec<u32>,
}

impl Arrival {
    /// Tip and base corners of the filled, six-world-unit arrival triangle.
    #[must_use]
    pub fn triangle(&self) -> [Point; 3] {
        let [dx, dy] = self.direction;
        let base = sub(self.tip, [dx * 6.0, dy * 6.0]);
        [
            self.tip,
            add(base, [-dy * 3.0, dx * 3.0]),
            add(base, [dy * 3.0, -dx * 3.0]),
        ]
    }
}

/// The reserved world rectangle for a direction's reference count.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "transport", derive(serde::Serialize, serde::Deserialize))]
pub struct LabelAnchor {
    pub at: Point,
    pub attach: Point,
    pub bounds: Rect,
}

#[derive(Clone, Copy)]
struct Piece {
    from: Point,
    to: Point,
    control: Option<Point>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct PieceKey {
    from: [u64; 2],
    to: [u64; 2],
    control: Option<[u64; 2]>,
    style: u32,
    feedback: bool,
}

type ArrivalKey = (u32, [u64; 2], [u64; 2], u32, bool);

pub(super) fn build(routes: &mut [RoutedDirection]) -> (Vec<Stroke>, Vec<Arrival>) {
    let raw: Vec<_> = routes.iter().map(|route| rounded(&route.points)).collect();
    let cuts = straight_cuts(&raw);
    let mut strokes = Vec::<Stroke>::new();
    let mut indices = BTreeMap::new();
    let mut arrivals = Vec::<Arrival>::new();
    let mut heads = BTreeMap::<ArrivalKey, usize>::new();
    for (route, pieces) in routes.iter_mut().zip(raw) {
        let direction = route.direction;
        let mut store = |piece: Piece| {
            let key = PieceKey {
                from: piece.from.map(bits),
                to: piece.to.map(bits),
                control: piece.control.map(|p| p.map(bits)),
                style: direction.style_group,
                feedback: route.feedback,
            };
            let index = *indices.entry(key).or_insert_with(|| {
                let next = strokes.len();
                strokes.push(Stroke {
                    from: piece.from,
                    to: piece.to,
                    control: piece.control,
                    style_group: direction.style_group,
                    feedback: route.feedback,
                    members: Vec::new(),
                });
                next
            });
            let members = &mut strokes[index].members;
            if members.last() != Some(&direction.id) {
                members.push(direction.id);
            }
            route.strokes.push(index);
        };
        for piece in pieces {
            if piece.control.is_some() {
                store(piece);
            } else {
                let run = axis(piece.from, piece.to);
                let offsets = &cuts[&(run, bits(piece.from[1 - run]))];
                let a = offsets
                    .binary_search_by(|v| v.total_cmp(&piece.from[run]))
                    .unwrap();
                let b = offsets
                    .binary_search_by(|v| v.total_cmp(&piece.to[run]))
                    .unwrap();
                for i in 0..a.abs_diff(b) {
                    let (start, end) = if a < b {
                        (a + i, a + i + 1)
                    } else {
                        (a - i, a - i - 1)
                    };
                    let mut from = piece.from;
                    let mut to = piece.to;
                    from[run] = offsets[start];
                    to[run] = offsets[end];
                    store(Piece {
                        from,
                        to,
                        control: None,
                    });
                }
            }
        }

        let [.., last, tip] = route.points.as_slice() else {
            continue;
        };
        let forward = unit(sub(*tip, *last));
        let key = (
            direction.to,
            tip.map(bits),
            forward.map(bits),
            direction.style_group,
            route.feedback,
        );
        let index = *heads.entry(key).or_insert_with(|| {
            let next = arrivals.len();
            arrivals.push(Arrival {
                target: direction.to,
                tip: *tip,
                direction: forward,
                style_group: direction.style_group,
                feedback: route.feedback,
                members: Vec::new(),
            });
            next
        });
        arrivals[index].members.push(direction.id);
        route.arrival = index;
    }
    (strokes, arrivals)
}

fn straight_cuts(raw: &[Vec<Piece>]) -> BTreeMap<(usize, u64), Vec<f64>> {
    let mut cuts = BTreeMap::<(usize, u64), Vec<f64>>::new();
    for piece in raw.iter().flatten() {
        if piece.control.is_none() {
            let run = axis(piece.from, piece.to);
            cuts.entry((run, bits(piece.from[1 - run])))
                .or_default()
                .extend([piece.from[run], piece.to[run]]);
        }
    }
    for line in cuts.values_mut() {
        line.sort_unstable_by(f64::total_cmp);
        line.dedup_by(|a, b| a.total_cmp(b).is_eq());
    }

    cuts
}

pub(super) fn place_labels(
    routes: &mut [RoutedDirection],
    strokes: &[Stroke],
    obstacle_boxes: &[Rect],
    labels: &BTreeMap<u32, LabelSize>,
    margin: bool,
    inline: bool,
) {
    const INLINE_OVERHANG: f64 = 4.0;
    let mut reserved = Vec::new();
    let distances: &[f64] = if inline {
        &[
            0.0, -3.0, -6.0, -9.0, -12.0, -16.0, -20.0, -24.0, -28.0, -32.0,
        ]
    } else {
        &[
            0.0, -3.0, -6.0, -9.0, 3.0, 8.0, 14.0, 22.0, 34.0, 50.0, 72.0, 100.0,
        ]
    };
    for route in routes.iter_mut() {
        let Some(size) = label_size(&route.direction, labels) else {
            continue;
        };
        let mut segments: Vec<_> = route.points.array_windows::<2>().copied().collect();
        let mut exclusive: Vec<_> = if inline {
            route
                .strokes
                .iter()
                .map(|&index| &strokes[index])
                .filter(|stroke| stroke.members.len() == 1 && stroke.control.is_none())
                .map(|stroke| [stroke.from, stroke.to])
                .collect()
        } else {
            Vec::new()
        };
        let mut result = None;
        'search: for (dedicated, segments) in [(true, &mut exclusive), (false, &mut segments)] {
            segments.sort_by(|a, b| length(sub(b[1], b[0])).total_cmp(&length(sub(a[1], a[0]))));
            for &distance in distances {
                for &[from, to] in &*segments {
                    let delta = sub(to, from);
                    let span_length = length(delta);
                    let run = axis(from, to);
                    let across = 1 - run;
                    let needed = if dedicated || distance > 0.0 {
                        3.0
                    } else {
                        size[run] + 4.0
                    };
                    if span_length < needed {
                        continue;
                    }
                    for fraction in [0.5, 0.35, 0.65, 0.2, 0.8, 0.1, 0.9] {
                        // An exclusive line can use a little of the empty space past its ends.
                        if dedicated
                            && span_length * f64::min(fraction, 1.0 - fraction) + INLINE_OVERHANG
                                < size[run] / 2.0
                        {
                            continue;
                        }
                        let attach = add(from, delta.map(|v| v * fraction));
                        for side in [-1.0, 1.0] {
                            let mut at = attach;
                            let mut lead = attach;
                            if distance > 0.0 {
                                at[across] += side * (size[across] / 2.0 + distance);
                                lead[across] += side * distance;
                            } else {
                                at[across] += side * f64::min(distance.abs(), size[across] / 2.0);
                            }
                            let bounds = Rect::at(sub(at, size.map(|v| v / 2.0)), size);
                            let leader = span(attach, lead);
                            let obstructions = |region| {
                                obstacle_boxes
                                    .iter()
                                    .chain(&reserved)
                                    .any(|&side| overlaps(region, side))
                                    || strokes.iter().any(|stroke| {
                                        if stroke.members.binary_search(&route.direction.id).is_ok()
                                            && (!dedicated || stroke.members.len() == 1)
                                        {
                                            return false;
                                        }
                                        let bounds = span(stroke.from, stroke.to);
                                        let bounds = stroke.control.map_or(bounds, |point| {
                                            bounds.include(span(point, point))
                                        });
                                        overlaps(region, bounds)
                                    })
                            };
                            if obstructions(bounds) || (distance > 0.0 && obstructions(leader)) {
                                continue;
                            }
                            result = Some(LabelAnchor { at, attach, bounds });
                            break 'search;
                        }
                    }
                }
            }
        }
        if let Some(label) = result {
            reserved.push(label.bounds);
            route.label = Some(label);
        }
    }
    if margin && !inline {
        place_margin_labels(routes, strokes, obstacle_boxes, &mut reserved, labels);
    }
}

pub(super) fn label_size(
    direction: &super::CompoundDirection,
    labels: &BTreeMap<u32, LabelSize>,
) -> Option<Point> {
    match labels.get(&direction.id) {
        Some(LabelSize::Omit) => None,
        Some(LabelSize::Measured(size)) => Some(*size),
        None => Some([
            12.0 + 7.0 * f64::from(direction.count.checked_ilog10().unwrap_or(0) + 1),
            16.0,
        ]),
    }
}

fn place_margin_labels(
    routes: &mut [RoutedDirection],
    strokes: &[Stroke],
    obstacle_boxes: &[Rect],
    reserved: &mut Vec<Rect>,
    labels: &BTreeMap<u32, LabelSize>,
) {
    let left = obstacle_boxes
        .iter()
        .map(|rect| rect.max[0])
        .chain(
            routes
                .iter()
                .flat_map(|route| route.points.iter().map(|p| p[0])),
        )
        .chain(reserved.iter().map(|rect| rect.max[0]))
        .fold(f64::NEG_INFINITY, f64::max)
        + 12.0;
    for route in routes.iter_mut().filter(|route| route.label.is_none()) {
        let Some(size) = label_size(&route.direction, labels) else {
            continue;
        };
        let attach = route
            .strokes
            .iter()
            .map(|&index| {
                let stroke = &strokes[index];
                let midpoint = |axis: usize| {
                    let middle = f64::midpoint(stroke.from[axis], stroke.to[axis]);
                    stroke
                        .control
                        .map_or(middle, |control| f64::midpoint(middle, control[axis]))
                };
                ([midpoint(0), midpoint(1)], stroke.members.len())
            })
            .min_by(|(a, members_a), (b, members_b)| {
                members_a.cmp(members_b).then_with(|| b[0].total_cmp(&a[0]))
            })
            .map_or(route.points[0], |(point, _)| point);
        let top = reserved
            .iter()
            .filter(|rect| rect.min[0] >= left)
            .map(|rect| rect.max[1] + 4.0)
            .fold(attach[1] - size[1] / 2.0, f64::max);
        let bounds = Rect::at([left, top], size);
        let at = add(bounds.min, size.map(|v| v / 2.0));
        reserved.push(bounds);
        route.label = Some(LabelAnchor { at, attach, bounds });
    }
}

fn overlaps(a: Rect, b: Rect) -> bool {
    (0..2).all(|axis| a.min[axis] < b.max[axis] && b.min[axis] < a.max[axis])
}

fn span(a: Point, b: Point) -> Rect {
    Rect {
        min: [a[0].min(b[0]), a[1].min(b[1])],
        max: [a[0].max(b[0]), a[1].max(b[1])],
    }
}

fn rounded(points: &[Point]) -> Vec<Piece> {
    let Some((&first, rest)) = points.split_first() else {
        return Vec::new();
    };
    let mut takeoff = first;
    let mut pieces = Vec::new();
    for &[previous, corner, next] in points.array_windows() {
        let incoming = sub(previous, corner);
        let outgoing = sub(next, corner);
        let radius = (length(incoming) / 2.0)
            .min(length(outgoing) / 2.0)
            .min(5.0);
        if axis(previous, corner) == axis(corner, next) || radius <= 0.0 {
            continue;
        }
        let entry = add(corner, unit(incoming).map(|v| v * radius));
        let exit = add(corner, unit(outgoing).map(|v| v * radius));
        line(&mut pieces, takeoff, entry);
        pieces.push(Piece {
            from: entry,
            to: exit,
            control: Some(corner),
        });
        takeoff = exit;
    }
    if let Some(&end) = rest.last() {
        line(&mut pieces, takeoff, end);
    }
    pieces
}

fn line(pieces: &mut Vec<Piece>, from: Point, to: Point) {
    if from.map(bits) != to.map(bits) {
        pieces.push(Piece {
            from,
            to,
            control: None,
        });
    }
}

fn bits(value: f64) -> u64 {
    (value + 0.0).to_bits()
}

fn axis(a: Point, b: Point) -> usize {
    usize::from(bits(a[0]) == bits(b[0]))
}

fn length(point: Point) -> f64 {
    point[0].abs() + point[1].abs()
}

fn unit(point: Point) -> Point {
    point.map(|value| {
        if value > 0.0 {
            1.0
        } else if value < 0.0 {
            -1.0
        } else {
            0.0
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CompoundDirection;

    #[test]
    fn inline_counts_prefer_exclusive_branches_to_a_longer_shared_arrival() {
        let mut routes = [[0.0, 30.0], [60.0, 30.0]].map(|[start, end]| {
            let id = u32::from(start > 0.0);
            RoutedDirection {
                direction: CompoundDirection {
                    id,
                    from: id,
                    to: 2,
                    count: 120,
                    style_group: 0,
                },
                points: vec![[0.0, start], [100.0, start], [100.0, end], [260.0, end]],
                borders: vec![],
                feedback: false,
                strokes: vec![],
                arrival: 0,
                label: None,
            }
        });
        let (strokes, _) = build(&mut routes);
        assert!(strokes.iter().any(|stroke| stroke.members == [0, 1]));
        place_labels(&mut routes, &strokes, &[], &BTreeMap::new(), true, true);
        for route in routes {
            let label = route.label.unwrap();
            assert!(label.attach[0] < 100.0, "{label:?}");
            assert!(label.bounds.contains(label.attach));
        }
    }

    #[test]
    fn a_measured_count_uses_its_branch_when_the_badge_can_overhang_the_join() {
        let mut routes = [[20.0, 40.0], [60.0, 40.0]].map(|[start, end]| {
            let id = u32::from(start > 20.0);
            RoutedDirection {
                direction: CompoundDirection {
                    id,
                    from: id,
                    to: 2,
                    count: 60,
                    style_group: 0,
                },
                points: vec![[0.0, start], [100.0, start], [100.0, end], [260.0, end]],
                borders: vec![],
                feedback: false,
                strokes: vec![],
                arrival: 0,
                label: None,
            }
        });
        let (strokes, _) = build(&mut routes);
        let sizes = BTreeMap::from([
            (0, LabelSize::Measured([102.0, 23.0])),
            (1, LabelSize::Measured([102.0, 23.0])),
        ]);
        place_labels(&mut routes, &strokes, &[], &sizes, true, true);
        for (route, y) in routes.iter().zip([20.0_f64, 60.0]) {
            let label = route.label.unwrap();
            assert_eq!(label.attach[1].to_bits(), y.to_bits(), "{label:?}");
            assert!(label.attach[0] < 100.0, "{label:?}");
        }
        let above_limit = BTreeMap::from([
            (0, LabelSize::Measured([104.0, 23.0])),
            (1, LabelSize::Omit),
        ]);
        place_labels(&mut routes, &strokes, &[], &above_limit, true, true);
        let label = routes[0].label.unwrap();
        assert!(label.attach[0] > 100.0, "{label:?}");
        assert_eq!(label.attach[1].to_bits(), 40.0_f64.to_bits());
    }

    #[test]
    fn a_count_with_no_clear_space_beside_its_line_uses_the_margin() {
        let mut routes = [RoutedDirection {
            direction: CompoundDirection {
                id: 1,
                from: 2,
                to: 3,
                count: 10_000,
                style_group: 0,
            },
            points: vec![[40.0, 0.0], [60.0, 0.0]],
            borders: vec![],
            feedback: false,
            strokes: vec![],
            arrival: 0,
            label: None,
        }];
        let boxes = [
            Rect::at([-200.0, -200.0], [400.0, 192.0]),
            Rect::at([-200.0, 8.0], [400.0, 192.0]),
        ];
        let (strokes, _) = build(&mut routes);
        place_labels(&mut routes, &strokes, &boxes, &BTreeMap::new(), true, false);
        let anchor = routes[0].label.unwrap();
        assert!(anchor.bounds.min[0] > 200.0);
        assert_eq!(anchor.attach.map(bits), [50.0, 0.0].map(bits));
    }

    #[test]
    fn an_inline_label_can_use_a_clear_slot_slightly_off_center() {
        for [height, offset] in [[16.0, 3.0], [4.0, 2.0]] {
            let mut routes = [RoutedDirection {
                direction: CompoundDirection {
                    id: 1,
                    from: 2,
                    to: 3,
                    count: 1,
                    style_group: 0,
                },
                points: vec![[0.0, 0.0], [140.0, 0.0]],
                borders: vec![],
                feedback: false,
                strokes: vec![],
                arrival: 0,
                label: None,
            }];
            let top = offset - height / 2.0;
            let bottom = offset + height / 2.0;
            let boxes = [
                Rect::at([-200.0, -200.0], [500.0, 200.0 + top]),
                Rect::at([-200.0, bottom], [500.0, 200.0 - bottom]),
            ];
            let labels = [(1, LabelSize::Measured([60.0, height]))].into();
            let (strokes, _) = build(&mut routes);
            place_labels(&mut routes, &strokes, &boxes, &labels, true, false);
            let anchor = routes[0].label.unwrap();
            assert_eq!(anchor.at.map(bits), [70.0, offset].map(bits));
            assert!(anchor.bounds.contains(anchor.attach));
        }
    }
}
