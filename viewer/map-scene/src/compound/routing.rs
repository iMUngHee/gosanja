mod search;

use std::collections::BTreeMap;

use crate::{LayerDirection, Point};

use super::{CompoundDirection, CompoundError, Graph, HEADER, Rect, add, sub};

const STEM: f64 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

impl Side {
    fn normal(self) -> Point {
        match self {
            Self::Top => [0.0, -1.0],
            Self::Right => [1.0, 0.0],
            Self::Bottom => [0.0, 1.0],
            Self::Left => [-1.0, 0.0],
        }
    }

    fn reverse(self) -> Self {
        match self {
            Self::Top => Self::Bottom,
            Self::Right => Self::Left,
            Self::Bottom => Self::Top,
            Self::Left => Self::Right,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct PortKey {
    item: usize,
    side: Side,
    // Actual departures, arrivals and border crossings have independent roles.
    mode: u8,
    member: u32,
    style: u32,
    feedback: bool,
}

struct Chain {
    from: PortKey,
    to: PortKey,
    exits: Vec<PortKey>,
    entries: Vec<PortKey>,
    source_inside: bool,
    target_inside: bool,
    common: usize,
    feedback: bool,
}

/// A crossing of an enclosing group border. The order follows the real direction.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "transport", derive(serde::Serialize, serde::Deserialize))]
pub struct BorderPort {
    pub container: u32,
    pub point: Point,
}

/// A complete directed path in ordinary world coordinates.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "transport", derive(serde::Serialize, serde::Deserialize))]
pub struct RoutedDirection {
    pub direction: CompoundDirection,
    pub points: Vec<Point>,
    pub borders: Vec<BorderPort>,
    pub feedback: bool,
    pub strokes: Vec<usize>,
    pub arrival: usize,
    pub label: Option<super::strokes::LabelAnchor>,
}

pub(super) fn route(
    graph: &Graph,
    boxes: &[Rect],
    slots: &[[usize; 2]],
    bounds: Rect,
) -> Result<Vec<RoutedDirection>, CompoundError> {
    let mut compartments = Vec::with_capacity(graph.children.len());
    for (i, children) in graph.children.iter().enumerate() {
        let frame = if i == graph.root() {
            outset(bounds, 32.0)
        } else {
            Rect {
                min: add(boxes[i].min, [2.0, HEADER + 2.0]),
                max: sub(boxes[i].max, [2.0; 2]),
            }
        };
        let obstacles = children
            .iter()
            .map(|&child| outset(boxes[child], search::LANE_PITCH))
            .collect();
        compartments.push(search::Compartment::new(frame, obstacles));
    }
    let mut chains = Vec::with_capacity(graph.directions.len());
    for edge in &graph.directions {
        chains.push(chain(graph, boxes, slots, *edge));
    }
    let ports = reserve_ports(graph, boxes, &chains, &mut compartments);
    let mut order: Vec<_> = (0..chains.len()).collect();
    for prioritized in 0..=5 {
        match route_in_order(graph, &chains, &ports, &order, compartments.clone()) {
            Ok(routes) => return Ok(routes),
            Err(CompoundError::Unroutable { edge }) if prioritized < 5 => {
                let index = graph
                    .directions
                    .binary_search_by_key(&edge, |dir| dir.id)
                    .expect("known direction");
                let position = order
                    .iter()
                    .position(|&i| i == index)
                    .expect("routing order");
                if position < prioritized {
                    return Err(CompoundError::Unroutable { edge });
                }
                order[prioritized..=position].rotate_right(1);
            }
            Err(error) => return Err(error),
        }
    }
    unreachable!("the final routing attempt returns its result")
}

fn route_in_order(
    graph: &Graph,
    chains: &[Chain],
    ports: &BTreeMap<PortKey, Port>,
    order: &[usize],
    mut compartments: Vec<search::Compartment>,
) -> Result<Vec<RoutedDirection>, CompoundError> {
    let stem = |key, inside| ports[&key].stem(inside);
    let mut paths = Vec::with_capacity(chains.len());
    for &index in order {
        let edge = &graph.directions[index];
        let chain = &chains[index];
        let routed_edge = search::RouteEdge {
            direction: *edge,
            feedback: chain.feedback,
        };
        let mut points = vec![ports[&chain.from].point];
        let mut borders = Vec::new();
        let mut current = stem(chain.from, chain.source_inside);
        points.push(current);
        let mut parent = if chain.source_inside {
            chain.from.item
        } else {
            graph.parents[chain.from.item]
        };
        for key in &chain.exits {
            let port = ports[key].point;
            let inside = stem(*key, true);
            compartments[parent].connect(routed_edge, current, inside, &mut points)?;
            current = stem(*key, false);
            points.extend([port, current]);
            borders.push(BorderPort {
                container: graph.items[key.item].id,
                point: port,
            });
            parent = graph.parents[key.item];
        }
        debug_assert_eq!(parent, chain.common);
        for key in chain.entries.iter().rev() {
            let port = ports[key].point;
            let outside = stem(*key, false);
            compartments[parent].connect(routed_edge, current, outside, &mut points)?;
            current = stem(*key, true);
            points.extend([port, current]);
            borders.push(BorderPort {
                container: graph.items[key.item].id,
                point: port,
            });
            parent = key.item;
        }
        let port = ports[&chain.to].point;
        compartments[parent].connect(
            routed_edge,
            current,
            stem(chain.to, chain.target_inside),
            &mut points,
        )?;
        points.push(port);
        paths.push(RoutedDirection {
            direction: *edge,
            points: simplify(points),
            borders,
            feedback: chain.feedback,
            strokes: Vec::new(),
            arrival: 0,
            label: None,
        });
    }
    paths.sort_unstable_by_key(|path| path.direction.id);
    Ok(paths)
}

struct Port {
    point: Point,
    side: Side,
}

impl Port {
    fn stem(&self, inside: bool) -> Point {
        offset(self.point, self.side, inside, STEM)
    }
}

fn reserve_ports(
    graph: &Graph,
    boxes: &[Rect],
    chains: &[Chain],
    compartments: &mut [search::Compartment],
) -> BTreeMap<PortKey, Port> {
    let mut terminals = BTreeMap::<PortKey, Vec<usize>>::new();
    for chain in chains {
        for (key, borders) in [(chain.from, &chain.exits), (chain.to, &chain.entries)] {
            terminals.entry(key).or_default().push(key.item);
            for &border in borders {
                terminals.entry(border).or_default().push(key.item);
            }
        }
    }
    let positions = place_ports(graph, boxes, &terminals);
    let ports: BTreeMap<_, _> = positions
        .into_iter()
        .map(|(key, point)| {
            (
                key,
                Port {
                    point,
                    side: key.side,
                },
            )
        })
        .collect();
    for (edge, chain) in graph.directions.iter().zip(chains) {
        for (key, inside) in [
            (chain.from, chain.source_inside),
            (chain.to, chain.target_inside),
        ] {
            let parent = if inside {
                key.item
            } else {
                graph.parents[key.item]
            };
            let tip = ports[&key].stem(inside);
            compartments[parent].reserve(ports[&key].point, tip);
            compartments[parent].protect(edge.id, tip);
        }
        for key in chain.exits.iter().chain(&chain.entries) {
            let inner = ports[key].stem(true);
            let outer = ports[key].stem(false);
            compartments[key.item].reserve(ports[key].point, inner);
            compartments[key.item].protect(edge.id, inner);
            compartments[graph.parents[key.item]].reserve(ports[key].point, outer);
            compartments[graph.parents[key.item]].protect(edge.id, outer);
        }
    }
    ports
}

fn chain(graph: &Graph, boxes: &[Rect], slots: &[[usize; 2]], edge: CompoundDirection) -> Chain {
    let from = graph.indices[&edge.from];
    let to = graph.indices[&edge.to];
    let common = if from == to {
        graph.parents[from]
    } else {
        ancestor(graph, from, to)
    };
    let feedback = graph
        .sibling_pair(from, to)
        .is_some_and(|(_, a, b)| slots[a][0] > slots[b][0]);
    let source_inside = common == from;
    let target_inside = common == to;
    let forward = match graph.flow {
        LayerDirection::Down => Side::Bottom,
        LayerDirection::Right => Side::Right,
    };
    let return_side = match graph.flow {
        LayerDirection::Down => Side::Right,
        LayerDirection::Right => Side::Bottom,
    };
    let border_side = |group: Rect, other: Rect| {
        if graph.flow == LayerDirection::Down && other.min[1] >= group.max[1] {
            Side::Bottom
        } else {
            lateral(group, other)
        }
    };
    let key = |item, side, mode, member| PortKey {
        item,
        side,
        mode,
        member,
        style: edge.style_group,
        feedback,
    };
    let borders = |endpoint, inside: bool, opposite, mode| {
        let mut result = Vec::new();
        if !inside {
            let mut index = graph.parents[endpoint];
            while index != common {
                let side = border_side(boxes[index], opposite);
                result.push(key(index, side, mode, graph.items[index].id));
                index = graph.parents[index];
            }
        }
        result
    };
    let exits = borders(from, source_inside, boxes[to], 2);
    let entries = borders(to, target_inside, boxes[from], 3);
    let sides = if from == to {
        (Side::Right, Side::Bottom)
    } else if feedback {
        (
            exits.first().map_or(return_side, |port| port.side),
            entries.first().map_or(return_side, |port| port.side),
        )
    } else {
        (
            if source_inside {
                lateral(boxes[from], boxes[to])
            } else {
                forward
            },
            if target_inside {
                lateral(boxes[to], boxes[from])
            } else if let Some(entry) = entries.first() {
                entry.side
            } else {
                forward.reverse()
            },
        )
    };
    Chain {
        from: key(from, sides.0, 0, edge.from),
        to: key(to, sides.1, 1, edge.to),
        exits,
        entries,
        source_inside,
        target_inside,
        common,
        feedback,
    }
}

fn ancestor(graph: &Graph, mut a: usize, mut b: usize) -> usize {
    while a != b {
        if b == graph.root() || (a != graph.root() && graph.depths[a] >= graph.depths[b]) {
            a = graph.parents[a];
        } else {
            b = graph.parents[b];
        }
    }
    a
}

fn lateral(group: Rect, toward: Rect) -> Side {
    let delta = sub(center(toward), center(group));
    // Lateral ports leave the header band free even for a route that goes up.
    if delta[0] >= 0.0 {
        Side::Right
    } else {
        Side::Left
    }
}

fn center(rect: Rect) -> Point {
    let [x, y] = add(rect.min, rect.max);
    [x / 2.0, y / 2.0]
}

fn place_ports(
    graph: &Graph,
    boxes: &[Rect],
    terminals: &BTreeMap<PortKey, Vec<usize>>,
) -> BTreeMap<PortKey, Point> {
    let grouped: Vec<_> = terminals.keys().copied().collect();
    let mut ports = BTreeMap::new();
    for face in grouped.chunk_by(|a, b| a.item == b.item && a.side == b.side) {
        let first = face[0];
        let rect = boxes[first.item];
        let cross = usize::from(matches!(first.side, Side::Left | Side::Right));
        let header = if cross == 1 && graph.items[first.item].container {
            HEADER
        } else {
            0.0
        };
        let lo = rect.min[cross] + header + 6.0;
        let hi = rect.max[cross] - 6.0;
        let pitch = 12.0_f64.min((hi - lo) / units(face.len() + 1));
        let mut preferred: Vec<_> = face
            .iter()
            .map(|&key| {
                let mut anchors: Vec<_> = terminals[&key]
                    .iter()
                    .map(|&i| center(boxes[i])[cross])
                    .collect();
                anchors.sort_by(f64::total_cmp);
                // A forward route enters a lateral face before branching down
                // to its targets. The median can put the entry past the first target.
                let anchor = if graph.flow == LayerDirection::Down
                    && cross == 1
                    && key.mode == 3
                    && !key.feedback
                {
                    anchors[0]
                } else {
                    anchors[anchors.len() / 2]
                };
                (key, anchor)
            })
            .collect();
        preferred.sort_by(|(a, x), (b, y)| x.total_cmp(y).then_with(|| a.cmp(b)));
        let mut minimum = lo;
        let mut remaining = face.len();
        for group in preferred.chunk_by(|(_, a), (_, b)| equal(*a, *b)) {
            let middle = units(group.len() - 1) / 2.0;
            for (i, &(key, center)) in group.iter().enumerate() {
                remaining -= 1;
                let ideal = center + pitch * (units(i) - middle);
                let upper = hi - pitch * units(remaining);
                let coordinate = ideal.max(minimum).min(upper);
                let point = match key.side {
                    Side::Top => [coordinate, rect.min[1]],
                    Side::Right => [rect.max[0], coordinate],
                    Side::Bottom => [coordinate, rect.max[1]],
                    Side::Left => [rect.min[0], coordinate],
                };
                ports.insert(key, point);
                minimum = coordinate + pitch;
            }
        }
    }
    ports
}

fn units(n: usize) -> f64 {
    f64::from(u32::try_from(n).expect("port count is bounded"))
}

fn offset(point: Point, side: Side, inside: bool, length: f64) -> Point {
    let amount = if inside { -length } else { length };
    add(point, side.normal().map(|n| n * amount))
}

fn outset(rect: Rect, margin: f64) -> Rect {
    Rect {
        min: sub(rect.min, [margin; 2]),
        max: add(rect.max, [margin; 2]),
    }
}

fn simplify(points: Vec<Point>) -> Vec<Point> {
    let mut out = Vec::new();
    for point in points {
        if let Some(&last) = out.last()
            && same(last, point)
        {
            continue;
        }
        if let [.., before, last] = out.as_mut_slice()
            && let Some(axis) = axis(*before, *last)
            && equal(last[1 - axis], point[1 - axis])
            && (last[axis] - before[axis]) * (point[axis] - last[axis]) > 0.0
        {
            *last = point;
            continue;
        }
        out.push(point);
    }
    out
}

fn equal(a: f64, b: f64) -> bool {
    a.total_cmp(&b).is_eq()
}

fn same(a: Point, b: Point) -> bool {
    equal(a[0], b[0]) && equal(a[1], b[1])
}

fn axis(a: Point, b: Point) -> Option<usize> {
    if equal(a[1], b[1]) {
        Some(0)
    } else if equal(a[0], b[0]) {
        Some(1)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CompoundInput, CompoundItem};

    #[test]
    fn other_group_ports_stay_centered_on_their_terminals() {
        let boxes = [
            Rect::at([0.0, 0.0], [240.0, 240.0]),
            Rect::at([30.0, 30.0], [20.0, 20.0]),
            Rect::at([110.0, 110.0], [20.0, 20.0]),
        ];
        let items: Vec<_> = (0..3)
            .map(|id| CompoundItem {
                id,
                parent: (id != 0).then_some(0),
                container: id == 0,
                rank: 0,
                ordinal: id,
                label: id.to_string(),
                kind: "folder".into(),
                language: String::new(),
                width: None,
                files: 0,
                definitions: 0,
            })
            .collect();
        for (flow, side, mode, feedback, point) in [
            (LayerDirection::Down, Side::Left, 2, false, [0.0, 120.0]),
            (LayerDirection::Down, Side::Bottom, 3, false, [120.0, 240.0]),
            (LayerDirection::Right, Side::Left, 3, false, [0.0, 120.0]),
            (LayerDirection::Down, Side::Left, 3, true, [0.0, 120.0]),
        ] {
            let graph = Graph::new(CompoundInput {
                items: items.clone(),
                flow,
                ..CompoundInput::default()
            })
            .unwrap();
            let key = PortKey {
                item: 0,
                side,
                mode,
                member: 0,
                style: 0,
                feedback,
            };
            let ports = place_ports(&graph, &boxes, &[(key, vec![1, 2])].into());
            assert!(
                same(ports[&key], point),
                "{flow:?} {key:?}: {:?}",
                ports[&key]
            );
        }
    }
}
