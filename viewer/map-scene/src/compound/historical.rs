use std::collections::{BTreeMap, BTreeSet};

use crate::LayerDirection;

use super::{
    CLEARANCE, CompoundError, CompoundInput, CompoundScene, Graph, HEADER, HistoricalArea,
    HistoricalInput, HistoricalLabels, LabelSize, PlacedItem, Rect, add, label_obstacles,
    placement, routing, strokes, sub, valid_point,
};

pub(super) fn include(
    mut scene: CompoundScene,
    historical: HistoricalInput,
) -> Result<CompoundScene, CompoundError> {
    if historical == HistoricalInput::default() {
        return Ok(scene);
    }
    let HistoricalInput {
        items,
        directions,
        labels,
    } = historical;
    if scene.directions.len() + directions.len() > super::DIRECTION_LIMIT {
        return Err(CompoundError::Capacity("direction count"));
    }
    for direction in &directions {
        if scene
            .directions
            .binary_search_by_key(&direction.id, |edge| edge.id)
            .is_ok()
        {
            return Err(CompoundError::InvalidGraph(direction.id));
        }
    }
    let graph = Graph::new(CompoundInput {
        items: scene
            .items
            .iter()
            .map(|placed| placed.item.clone())
            .chain(items.iter().cloned())
            .collect(),
        directions,
        pins: Vec::new(),
        flow: scene.flow,
    })?;
    for (&id, label) in &labels {
        if graph
            .directions
            .binary_search_by_key(&id, |edge| edge.id)
            .is_err()
            || matches!(label, LabelSize::Measured(size) if !size.iter().all(|&v| v > 0.0 && v <= 65_536.0))
        {
            return Err(CompoundError::InvalidGraph(id));
        }
    }
    let mut rects = vec![None; graph.root()];
    let mut slots = vec![[0; 2]; graph.root()];
    for item in &scene.items {
        let i = graph.indices[&item.item.id];
        rects[i] = Some(item.bounds);
        slots[i] = [item.rank, item.ordinal];
    }
    let protected: Vec<_> = scene
        .routes
        .iter()
        .flat_map(|route| {
            route
                .points
                .windows(2)
                .map(|segment| {
                    Rect::at(segment[0], [0.0; 2]).include(Rect::at(segment[1], [0.0; 2]))
                })
                .chain(route.label.map(|label| label.bounds))
        })
        .collect();
    scene.historical_areas = place(&scene, &graph, items, &protected, &mut rects, &mut slots)?;
    let rects: Vec<_> = rects
        .into_iter()
        .map(|rect| rect.expect("placement covers admitted items"))
        .collect();
    append_routes(&mut scene, &graph, &rects, &slots, &labels)?;
    let items = graph
        .items
        .into_iter()
        .enumerate()
        .map(|(i, item)| {
            let [rank, ordinal] = slots[i];
            PlacedItem {
                pinned: scene.item(item.id).is_some_and(|old| old.pinned),
                item,
                bounds: rects[i],
                depth: graph.depths[i],
                rank,
                ordinal,
            }
        })
        .collect();
    scene.items = items;
    scene.directions.extend(graph.directions);
    scene.directions.sort_unstable_by_key(|edge| edge.id);
    scene.labels.extend(labels);
    Ok(scene)
}

fn append_routes(
    scene: &mut CompoundScene,
    graph: &Graph,
    rects: &[Rect],
    slots: &[[usize; 2]],
    labels: &BTreeMap<u32, LabelSize>,
) -> Result<(), CompoundError> {
    scene.historical_labels = Some(HistoricalLabels {
        directions: graph
            .directions
            .iter()
            .map(|direction| direction.id)
            .collect(),
        current_obstacles: label_obstacles(
            scene
                .items
                .iter()
                .map(|item| (item.item.container, item.bounds)),
        ),
        current_strokes: scene.strokes.len(),
    });
    let bounds = rects
        .iter()
        .copied()
        .chain(scene.historical_areas.iter().map(|area| area.bounds))
        .fold(scene.bounds, Rect::include);
    let physical_graph = if scene.historical_areas.is_empty() {
        None
    } else {
        let detached: BTreeSet<_> = scene
            .historical_areas
            .iter()
            .flat_map(|area| &area.items)
            .collect();
        let items = graph
            .items
            .iter()
            .cloned()
            .map(|mut item| {
                if detached.contains(&item.id) {
                    item.parent = None;
                }
                item
            })
            .collect();
        Some(Graph::new(CompoundInput {
            items,
            directions: graph.directions.clone(),
            flow: graph.flow,
            ..CompoundInput::default()
        })?)
    };
    let mut routes = routing::route(
        physical_graph.as_ref().unwrap_or(graph),
        rects,
        slots,
        bounds,
    )?;
    let (strokes, arrivals) = strokes::build(&mut routes);
    for route in &mut routes {
        for stroke in &mut route.strokes {
            *stroke += scene.strokes.len();
        }
        route.arrival += scene.arrivals.len();
    }
    scene.strokes.extend(strokes);
    let mut obstacles = label_obstacles(
        graph
            .items
            .iter()
            .zip(rects)
            .map(|(item, &rect)| (item.container, rect)),
    );
    obstacles.extend(
        scene
            .routes
            .iter()
            .filter_map(|route| route.label.map(|label| label.bounds)),
    );
    if routes.len() <= 128 {
        let small = routes.len() <= 12;
        strokes::place_labels(&mut routes, &scene.strokes, &obstacles, labels, small, true);
    }
    scene.bounds = routes.iter().fold(bounds, |area, route| {
        let area = route
            .points
            .iter()
            .fold(area, |area, &point| area.include(Rect::at(point, [0.0; 2])));
        route.label.map_or(area, |label| area.include(label.bounds))
    });
    scene.routes.extend(routes);
    scene
        .routes
        .sort_unstable_by_key(|route| route.direction.id);
    scene.arrivals.extend(arrivals);
    Ok(())
}

fn place(
    scene: &CompoundScene,
    graph: &Graph,
    mut items: Vec<super::CompoundItem>,
    protected: &[Rect],
    rects: &mut [Option<Rect>],
    slots: &mut [[usize; 2]],
) -> Result<Vec<HistoricalArea>, CompoundError> {
    let mut attached = Vec::<HistoricalArea>::new();
    for item in &mut items {
        if item.parent.is_some_and(|id| scene.item(id).is_some()) {
            item.parent = None;
        }
    }
    let forest = Graph::new(CompoundInput {
        items,
        flow: graph.flow,
        ..CompoundInput::default()
    })?;
    let (local, local_slots) = placement::place(&forest, 0.0, false, &BTreeMap::new())?;
    for &root in &forest.children[forest.root()] {
        let i = graph.indices[&forest.items[root].id];
        let parent = graph.parents[i];
        let area = rects.get(parent).copied().flatten();
        let cross = usize::from(graph.flow == LayerDirection::Right);
        let minimum = area.map(|rect| add(rect.min, [CLEARANCE, HEADER + CLEARANCE]));
        let siblings = graph.children[parent]
            .iter()
            .filter_map(|&index| rects[index]);
        let size = local[root].size();
        let mut requested = scene.bounds.min;
        requested[cross] = rects
            .iter()
            .flatten()
            .fold(scene.bounds.max[cross], |edge, rect| {
                edge.max(rect.max[cross])
            })
            + CLEARANCE;
        let origin = if let (Some(area), Some(minimum)) = (area, minimum) {
            let obstacles = siblings.chain(
                protected
                    .iter()
                    .copied()
                    .filter(|&rect| overlaps(area, rect)),
            );
            placement::nearest(minimum, size, obstacles, Some(minimum))
        } else {
            requested
        };
        let mut right = origin;
        let mut down = origin;
        if let Some(area) = area {
            right[0] = area.max[0] + CLEARANCE;
            down[1] = area.max[1] + CLEARANCE;
        }
        let candidates = if cross == 0 {
            [origin, right, down]
        } else {
            [origin, down, right]
        };
        let placed = candidates.into_iter().find_map(|origin| {
            let card = Rect::at(origin, size);
            if !valid_point(card.min)
                || !valid_point(card.max)
                || graph.children[parent]
                    .iter()
                    .filter_map(|&index| rects[index])
                    .any(|rect| overlaps(rect, card))
                || protected.iter().copied().any(|rect| overlaps(card, rect))
            {
                return None;
            }
            grow(graph, parent, card, protected, rects).map(|frames| {
                for (index, frame) in frames {
                    rects[index] = Some(frame);
                }
                card
            })
        });
        let placed = if let Some(placed) = placed {
            placed
        } else {
            let id = forest.items[root].id;
            let frame = area.ok_or(CompoundError::HistoricalPlacement { item: id })?;
            let bounds = attachment(graph, frame, size, protected, rects, &attached)
                .ok_or(CompoundError::HistoricalPlacement { item: id })?;
            attached.push(HistoricalArea {
                group: graph.items[parent].id,
                items: vec![id],
                bounds,
            });
            Rect::at(add(bounds.min, [CLEARANCE, HEADER + CLEARANCE]), size)
        };
        let delta = sub(placed.min, local[root].min);
        let mut pending = vec![root];
        while let Some(index) = pending.pop() {
            let i = graph.indices[&forest.items[index].id];
            rects[i] = Some(local[index].shifted(delta));
            slots[i] = local_slots[index];
            pending.extend(&forest.children[index]);
        }
    }
    Ok(attached)
}

fn attachment(
    graph: &Graph,
    frame: Rect,
    card: crate::Point,
    protected: &[Rect],
    rects: &[Option<Rect>],
    attached: &[HistoricalArea],
) -> Option<Rect> {
    let size = add(card, [2.0 * CLEARANCE, HEADER + 2.0 * CLEARANCE]);
    let seeds = [
        [frame.max[0] + CLEARANCE, frame.min[1]],
        [frame.min[0], frame.max[1] + CLEARANCE],
        [frame.min[0] - size[0] - CLEARANCE, frame.min[1]],
        [frame.min[0], frame.min[1] - size[1] - CLEARANCE],
    ];
    let obstacles: Vec<_> = graph.children[graph.root()]
        .iter()
        .filter_map(|&i| rects[i])
        .chain(protected.iter().copied())
        .chain(attached.iter().map(|area| area.bounds))
        .collect();
    seeds
        .into_iter()
        .map(|seed| {
            Rect::at(
                placement::nearest(seed, size, obstacles.iter().copied(), None),
                size,
            )
        })
        .filter(|rect| valid_point(rect.min) && valid_point(rect.max))
        .min_by(|a, b| {
            let distance = |rect: &Rect| {
                (0..2)
                    .map(|i| {
                        (rect.min[i] - frame.max[i])
                            .max(frame.min[i] - rect.max[i])
                            .max(0.0)
                    })
                    .map(|dx| dx * dx)
                    .sum::<f64>()
            };
            distance(a).total_cmp(&distance(b))
        })
}

fn grow(
    graph: &Graph,
    mut parent: usize,
    mut inside: Rect,
    protected: &[Rect],
    rects: &[Option<Rect>],
) -> Option<Vec<(usize, Rect)>> {
    let mut changes = Vec::new();
    while let Some(frame) = rects.get(parent).copied().flatten() {
        let extent = add(inside.max, [CLEARANCE; 2]);
        if frame.contains(extent) {
            break;
        }
        let grown = frame.include(Rect::at(extent, [0.0; 2]));
        let outside = [
            Rect {
                min: [frame.max[0], frame.min[1]],
                max: grown.max,
            },
            Rect {
                min: [frame.min[0], frame.max[1]],
                max: [frame.max[0], grown.max[1]],
            },
        ];
        if !valid_point(grown.max)
            || outside
                .into_iter()
                .any(|part| protected.iter().copied().any(|rect| overlaps(part, rect)))
            || graph.children[graph.parents[parent]]
                .iter()
                .filter(|&&i| i != parent)
                .filter_map(|&i| rects[i])
                .any(|sibling| overlaps(grown, sibling))
        {
            return None;
        }
        changes.push((parent, grown));
        inside = grown;
        parent = graph.parents[parent];
    }
    Some(changes)
}

fn overlaps(a: Rect, b: Rect) -> bool {
    (0..2).all(|i| a.min[i] < b.max[i] && b.min[i] < a.max[i])
}
