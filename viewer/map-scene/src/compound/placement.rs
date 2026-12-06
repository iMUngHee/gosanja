use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap},
};

use crate::{LayerDirection, Point, layered::sibling_rows};

use super::{CARD_HEIGHT, CARD_WIDTH, CLEARANCE, CompoundError, Graph, HEADER, Rect, add, sub};

const ROW_GAP: f64 = 30.0;
const COLUMN_GAP: f64 = 24.0;
const PADDING: f64 = 24.0;
const LABEL_RUN_PADDING: f64 = 24.0;
// At 70%, a full vertical row fits the 770 px map with its opening insets.
const VERTICAL_ROW_WIDTH: f64 = 1040.0;

pub(super) fn place(
    graph: &Graph,
    routing_space: f64,
    ordered_root: bool,
    label_extents: &BTreeMap<u32, f64>,
) -> Result<(Vec<Rect>, Vec<[usize; 2]>), CompoundError> {
    let root = graph.root();
    let mut sizes = vec![[0.0; 2]; root + 1];
    let mut local = vec![([0.0; 2], [0; 2]); root];
    let mut edges = vec![Vec::new(); root + 1];
    for direction in &graph.directions {
        let a = graph.indices[&direction.from];
        let b = graph.indices[&direction.to];
        if let Some((parent, source, target)) = graph.sibling_pair(a, b) {
            edges[parent].push((
                direction.id,
                source,
                target,
                i64::from(direction.count.clamp(1, 999)),
            ));
        }
    }
    let mut order: Vec<_> = (0..root).collect();
    order.sort_unstable_by_key(|&index| Reverse(graph.depths[index]));
    order.push(root);
    let small_scope = graph.directions.len() <= 12;

    for &parent in &order {
        let mut children = graph.children[parent].clone();
        children.sort_unstable_by_key(|&child| {
            let item = &graph.items[child];
            (item.rank, item.ordinal, item.id)
        });
        let ids: Vec<_> = children.iter().map(|&i| graph.items[i].id).collect();
        let indices: BTreeMap<_, _> = children
            .iter()
            .enumerate()
            .map(|(i, &child)| (child, i))
            .collect();
        for (_, from, to, _) in &mut edges[parent] {
            *from = indices[from];
            *to = indices[to];
        }
        let rows = sibling_layers(
            graph,
            &children,
            &ids,
            &edges[parent],
            parent == root,
            ordered_root,
        );
        let width = if parent == root {
            0.0
        } else {
            graph.items[parent]
                .width
                .unwrap_or(CARD_WIDTH)
                .max(CARD_WIDTH)
        };
        if parent == root || graph.items[parent].container {
            let mut padding = [PADDING + routing_space; 2];
            if parent == root {
                padding = [0.0; 2];
            } else if children.len() >= 5 {
                // Expanded banks need room for forward and return tracks at the border.
                let cross = usize::from(graph.flow == LayerDirection::Right);
                padding[cross] += 16.0;
            }
            let inset = if parent == root {
                padding
            } else {
                add(padding, [0.0, HEADER])
            };
            let column_gap = COLUMN_GAP + routing_space;
            let rows = wrap_rows(
                rows,
                &children,
                &sizes,
                (graph.flow, column_gap),
                padding[0],
            );
            let gaps = layer_gaps(
                &rows,
                &edges[parent],
                routing_space,
                label_extents,
                small_scope,
            );
            let content = pack(
                (graph.flow, column_gap),
                &gaps,
                &children,
                &rows,
                &sizes,
                &mut local,
                inset,
            );
            let padded = add(content, padding);
            sizes[parent] = [padded[0].max(width), padded[1].max(CARD_HEIGHT)];
        } else {
            sizes[parent] = [width, CARD_HEIGHT];
        }
    }

    let placed = place_rectangles(graph, &order, &local, &sizes)?;
    Ok((placed, local.into_iter().map(|(_, slot)| slot).collect()))
}

fn sibling_layers(
    graph: &Graph,
    children: &[usize],
    ids: &[u32],
    edges: &[(u32, usize, usize, i64)],
    root: bool,
    ordered_root: bool,
) -> Vec<Vec<usize>> {
    // Connected horizontal root containers need separate ranks to face each other.
    if root && ordered_root {
        (0..children.len()).map(|index| vec![index]).collect()
    } else if children.len() <= 4
        && children.iter().all(|&child| graph.items[child].container)
        && (!root || graph.flow == LayerDirection::Down || edges.is_empty())
    {
        vec![(0..children.len()).collect()]
    } else if edges.is_empty() {
        (0..children.len())
            .collect::<Vec<_>>()
            .chunks(4)
            .map(<[_]>::to_vec)
            .collect()
    } else {
        sibling_rows(ids, edges)
    }
}

fn wrap_rows(
    rows: Vec<Vec<usize>>,
    children: &[usize],
    sizes: &[Point],
    (flow, gap): (LayerDirection, f64),
    padding: f64,
) -> Vec<Vec<usize>> {
    if flow == LayerDirection::Right {
        return rows;
    }
    let available = VERTICAL_ROW_WIDTH - 2.0 * padding;
    let mut wrapped = Vec::new();
    for row in rows {
        let mut band = Vec::new();
        let mut used = 0.0;
        for index in row {
            let width = sizes[children[index]][0];
            if !band.is_empty() && used + gap + width > available {
                wrapped.push(std::mem::take(&mut band));
                used = 0.0;
            }
            used += width + if band.is_empty() { 0.0 } else { gap };
            band.push(index);
        }
        wrapped.push(band);
    }
    wrapped
}

fn pack(
    (flow, column_gap): (LayerDirection, f64),
    gaps: &[f64],
    children: &[usize],
    rows: &[Vec<usize>],
    sizes: &[Point],
    placements: &mut [(Point, [usize; 2])],
    inset: Point,
) -> Point {
    let axis = usize::from(flow == LayerDirection::Down);
    let cross = 1 - axis;
    let extent = |row: &[usize]| {
        let count = u32::try_from(row.len().saturating_sub(1)).expect("limited item count");
        row.iter().map(|&i| sizes[children[i]][cross]).sum::<f64>() + f64::from(count) * column_gap
    };
    let cross_extent = rows.iter().map(|row| extent(row)).fold(0.0, f64::max);
    let mut next = inset[axis];
    for (rank, row) in rows.iter().filter(|row| !row.is_empty()).enumerate() {
        let mut side = inset[cross] + (cross_extent - extent(row)) / 2.0;
        let mut depth: f64 = 0.0;
        for (ordinal, &i) in row.iter().enumerate() {
            let item = children[i];
            let (origin, slot) = &mut placements[item];
            origin[axis] = next;
            origin[cross] = side;
            *slot = [rank, ordinal];
            side += sizes[item][cross] + column_gap;
            depth = depth.max(sizes[item][axis]);
        }
        next += depth + gaps.get(rank).copied().unwrap_or(0.0);
    }
    let mut extent = inset;
    extent[axis] = next;
    extent[cross] += cross_extent;
    extent
}

fn layer_gaps(
    rows: &[Vec<usize>],
    edges: &[(u32, usize, usize, i64)],
    routing_space: f64,
    label_extents: &BTreeMap<u32, f64>,
    always_label: bool,
) -> Vec<f64> {
    let mut rank = vec![0; rows.iter().map(Vec::len).sum()];
    for (i, row) in rows.iter().enumerate() {
        for &item in row {
            rank[item] = i;
        }
    }
    let transitions = rows.len().saturating_sub(1);
    let mut difference = vec![0_i32; transitions + 1];
    let mut starts = vec![Vec::new(); transitions];
    for &(id, from, to, _) in edges {
        let a = rank[from].min(rank[to]);
        let b = rank[from].max(rank[to]);
        difference[a] += 1;
        difference[b] -= 1;
        if a < b
            && let Some(&width) = label_extents.get(&id)
        {
            // Positive finite widths sort in the same order as their IEEE bits.
            starts[a].push((width.to_bits(), b));
        }
    }
    let mut demand = 0;
    let mut active = BinaryHeap::new();
    difference
        .into_iter()
        .zip(starts)
        .enumerate()
        .map(|(rank, (change, entering))| {
            demand += change;
            active.extend(entering);
            while active.peek().is_some_and(|&(_, end)| end <= rank) {
                active.pop();
            }
            let gap = active.peek().map_or(ROW_GAP, |&(bits, _)| {
                let branch_room = if always_label {
                    12.0 * f64::from((demand - 1).clamp(0, 4))
                } else {
                    0.0
                };
                ROW_GAP.max(f64::from_bits(bits) + LABEL_RUN_PADDING + branch_room)
            });
            gap + routing_space + f64::from((demand - 4).clamp(0, 12))
        })
        .collect()
}

fn place_rectangles(
    graph: &Graph,
    order: &[usize],
    local: &[(Point, [usize; 2])],
    sizes: &[Point],
) -> Result<Vec<Rect>, CompoundError> {
    let root = graph.root();
    let mut placed = vec![Rect::at([0.0; 2], [0.0; 2]); root];
    let mut pending = vec![(root, [0.0; 2])];
    while let Some((parent, origin)) = pending.pop() {
        for &child in &graph.children[parent] {
            let requested = graph.pins[child].unwrap_or_else(|| add(origin, local[child].0));
            placed[child] = Rect::at(requested, sizes[child]);
            pending.push((child, requested));
        }
    }
    if graph.pins.iter().all(Option::is_none) {
        return Ok(placed);
    }
    let mut anchors = vec![None; graph.root() + 1];
    for &parent in order {
        if parent != graph.root() && graph.pins[parent].is_some() {
            anchors[parent] = Some(graph.items[parent].id);
        }
        for &child in &graph.children[parent] {
            anchors[parent] = anchors[parent].or(anchors[child]);
        }
        let children = &graph.children[parent];
        for (&child, earlier) in children.iter().zip(0..) {
            if let Some(first) = anchors[child] {
                for &other in &children[..earlier] {
                    if let Some(second) = anchors[other]
                        && conflict(placed[child], placed[other])
                    {
                        return Err(CompoundError::PinConflict { first, second });
                    }
                }
            }
        }
        for &child in children {
            if anchors[child].is_none() {
                let current = placed[child];
                let others = children.iter().filter(|&&i| child != i).map(|&i| placed[i]);
                let near = nearest(current.min, current.size(), others.clone(), None);
                let movement = sub(near, current.min);
                let distance = movement[0].hypot(movement[1]);
                let axis = usize::from(graph.flow == LayerDirection::Right);
                let aligned = others
                    .clone()
                    .flat_map(|rect| {
                        [
                            rect.min[axis] - current.size()[axis] - CLEARANCE,
                            rect.max[axis] + CLEARANCE,
                        ]
                    })
                    .filter(|&value| (value - current.min[axis]).abs() <= distance + 24.0)
                    .filter_map(|value| {
                        let mut point = current.min;
                        point[axis] = value;
                        others
                            .clone()
                            .all(|r| !conflict(current.shifted(sub(point, current.min)), r))
                            .then_some(point)
                    })
                    .min_by(|a, b| {
                        (a[axis] - current.min[axis])
                            .abs()
                            .total_cmp(&(b[axis] - current.min[axis]).abs())
                    });
                let next = if distance > 0.0 {
                    aligned.unwrap_or(near)
                } else {
                    near
                };
                if (0..2).any(|axis| !next[axis].total_cmp(&current.min[axis]).is_eq()) {
                    shift(graph, &mut placed, child, sub(next, current.min));
                }
            }
        }
        if parent != graph.root()
            && let Some(enclosed) = children.iter().map(|&i| placed[i]).reduce(Rect::include)
        {
            let required = Rect {
                min: sub(enclosed.min, [CLEARANCE, HEADER + CLEARANCE]),
                max: add(enclosed.max, [CLEARANCE; 2]),
            };
            let old = placed[parent];
            if graph.pins[parent].is_some()
                && (required.min[0] < old.min[0] || required.min[1] < old.min[1])
            {
                let other = children
                    .iter()
                    .find_map(|&child| anchors[child])
                    .unwrap_or(graph.items[parent].id);
                return Err(CompoundError::PinConflict {
                    first: graph.items[parent].id,
                    second: other,
                });
            }
            placed[parent] = old.include(required);
        }
    }
    Ok(placed)
}

fn shift(graph: &Graph, placed: &mut [Rect], root: usize, delta: Point) {
    let mut pending = vec![root];
    while let Some(item) = pending.pop() {
        placed[item] = placed[item].shifted(delta);
        pending.extend(&graph.children[item]);
    }
}

fn conflict(a: Rect, b: Rect) -> bool {
    a.min[0] < b.max[0] + CLEARANCE
        && b.min[0] < a.max[0] + CLEARANCE
        && a.min[1] < b.max[1] + CLEARANCE
        && b.min[1] < a.max[1] + CLEARANCE
}

/// The nearest point outside the union of forbidden open origin rectangles
/// lies on the requested x coordinate or an obstacle boundary x coordinate.
pub(super) fn nearest(
    requested: Point,
    extent: Point,
    obstacles: impl IntoIterator<Item = Rect>,
    minimum: Option<Point>,
) -> Point {
    let minimum = minimum.unwrap_or([f64::NEG_INFINITY; 2]);
    let limited = [requested[0].max(minimum[0]), requested[1].max(minimum[1])];
    let blocked: Vec<_> = obstacles
        .into_iter()
        .map(|rect| Rect {
            min: sub(sub(rect.min, extent), [CLEARANCE; 2]),
            max: add(rect.max, [CLEARANCE; 2]),
        })
        .collect();
    if blocked.iter().all(|area| !area.interior(limited)) {
        return limited;
    }
    let [x, y] = requested;
    let mut best = (f64::INFINITY, x, y);
    let mut points: Vec<_> = blocked.iter().flat_map(|r| [r.min[0], r.max[0]]).collect();
    points.push(limited[0]);
    points.sort_unstable_by(f64::total_cmp);
    points.dedup_by(|a, b| a.total_cmp(b).is_eq());
    let mut intervals = Vec::with_capacity(blocked.len());
    for at in points.into_iter().filter(|&x| x >= minimum[0]) {
        intervals.clear();
        intervals.extend(
            blocked
                .iter()
                .filter(|r| r.min[0] < at && at < r.max[0])
                .map(|r| [r.min[1], r.max[1]]),
        );
        intervals.sort_unstable_by(|a, b| a[0].total_cmp(&b[0]));
        let mut merged = [f64::NEG_INFINITY; 2];
        for [low, high] in intervals.iter().copied() {
            if low < merged[1] {
                merged[1] = merged[1].max(high);
            } else {
                if merged[0] < limited[1] && limited[1] < merged[1] {
                    break;
                }
                merged = [low, high];
            }
        }
        let candidates = if merged[0] < limited[1] && limited[1] < merged[1] {
            merged
        } else {
            [limited[1]; 2]
        };
        for ordinate in candidates.into_iter().filter(|&y| y >= minimum[1]) {
            let distance = (at - x).hypot(ordinate - y);
            if (distance, at, ordinate) < best {
                best = (distance, at, ordinate);
            }
        }
    }
    [best.1, best.2]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CompoundDirection, CompoundInput, CompoundItem, CompoundScene};

    #[test]
    fn wide_vertical_layers_wrap_without_dropping_the_direction() {
        let items = (0..14)
            .map(|id| CompoundItem {
                id,
                parent: None,
                container: false,
                rank: 0,
                ordinal: id,
                label: id.to_string(),
                kind: "function".into(),
                language: "rust".into(),
                width: Some(170.0),
                files: 0,
                definitions: 0,
            })
            .collect();
        let graph = CompoundInput {
            items,
            directions: vec![CompoundDirection {
                id: 0,
                from: 0,
                to: 1,
                count: 1,
                style_group: 0,
            }],
            flow: LayerDirection::Down,
            ..CompoundInput::default()
        };
        let scene = CompoundScene::layout(graph).unwrap();
        assert_eq!(scene.items().len(), 14);
        assert_eq!(scene.routes().len(), 1);
        assert!(scene.bounds().size()[0] <= 1040.0);
    }
}
