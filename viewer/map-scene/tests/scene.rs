use std::collections::{BTreeMap, BTreeSet};

use gosanja_viewer_map_scene::{
    EdgeInput, LABEL_MINIMUM_ZOOM, LayerDirection, LayoutError, MINIMUM_LANE_PITCH, MapView,
    NodeInput, Scene, Selection,
};

fn node(id: u32, rank: u32, ordinal: u32) -> NodeInput {
    NodeInput {
        id,
        rank,
        ordinal,
        label: format!("module/{id}"),
    }
}

fn edge(id: u32, source: u32, target: u32) -> EdgeInput {
    EdgeInput {
        id,
        source,
        target,
        label: format!("reference {id}"),
    }
}

#[test]
fn layered_paths_keep_direction_ports_and_geometry_when_inputs_are_reversed() {
    let nodes = vec![node(1, 9, 0), node(2, 4, 0), node(3, 4, 1)];
    let mut edges = vec![
        edge(1, 1, 2),
        edge(2, 2, 3),
        edge(3, 1, 3),
        edge(4, 3, 1),
        edge(5, 2, 2),
    ];
    for direction in &mut edges[..3] {
        direction.label = "5".into();
    }
    let widths = BTreeMap::from([(2, 185.5)]);
    for direction in [LayerDirection::Down, LayerDirection::Right] {
        let scene =
            Scene::layout_layered_in(nodes.clone(), edges.clone(), &widths, direction).unwrap();
        let reversed_nodes = nodes.iter().rev().cloned().collect();
        let reversed_edges = edges.iter().rev().cloned().collect();
        assert_eq!(
            scene,
            Scene::layout_layered_in(reversed_nodes, reversed_edges, &widths, direction).unwrap()
        );
        assert!(!scene.uses_fixed_order());
        let card = |id| {
            scene
                .cards()
                .iter()
                .find(|card| card.node.id == id)
                .unwrap()
        };
        let [source, middle, target] = [card(1), card(2), card(3)];
        let flow = usize::from(direction == LayerDirection::Down);
        let cross = 1 - flow;
        assert!(
            source.origin[flow] < middle.origin[flow] && middle.origin[flow] < target.origin[flow]
        );
        assert!((middle.size[0] - 185.5).abs() < f64::EPSILON);
        assert!(scene.cards().iter().all(|card| nodes.contains(&card.node)));
        for route in scene.connections() {
            assert!(edges.contains(&route.edge));
            let [.., approach, arrival] = route.points.as_slice() else {
                panic!("expected the arrival stem");
            };
            assert!((route.label_at[cross] - arrival[cross]).abs() < f64::EPSILON);
            assert!(route.label_at[flow] > approach[flow].min(arrival[flow]));
            assert!(route.label_at[flow] < approach[flow].max(arrival[flow]));
            for (id, point) in [
                (route.edge.source, route.points[0]),
                (route.edge.target, *route.points.last().unwrap()),
            ] {
                let card = card(id);
                assert!(
                    point[cross] > card.origin[cross]
                        && point[cross] < card.origin[cross] + card.size[cross]
                );
                assert!(
                    (point[flow] - card.origin[flow]).abs() < f64::EPSILON
                        || (point[flow] - card.origin[flow] - card.size[flow]).abs() < f64::EPSILON
                );
            }
            for &[[ax, ay], [bx, by]] in route.points.array_windows() {
                assert!((ax - bx).abs() < f64::EPSILON || (ay - by).abs() < f64::EPSILON);
                for card in scene.cards() {
                    let [x, y] = card.origin;
                    let [w, h] = card.size;
                    assert!(
                        ax.max(bx) <= x
                            || ax.min(bx) >= x + w
                            || ay.max(by) <= y
                            || ay.min(by) >= y + h
                    );
                }
            }
        }
        let [first, second, long, feedback, looped] = scene.connections() else {
            panic!("expected every direction");
        };
        assert_eq!(first.points[0], long.points[0]);
        let arrival_distance =
            (second.points.last().unwrap()[cross] - long.points.last().unwrap()[cross]).abs();
        assert!(arrival_distance * LABEL_MINIMUM_ZOOM >= 4.0);
        assert!(feedback.points[0][flow] > feedback.points.last().unwrap()[flow]);
        assert_eq!(looped.points.len(), 4);
        assert!(looped.points[0][cross] < looped.points[3][cross]);
    }
}

#[test]
fn rightward_routes_leave_their_own_card_in_a_column_with_mixed_widths() {
    let scene = Scene::layout_layered_in(
        vec![node(1, 0, 0), node(2, 0, 1), node(3, 1, 0)],
        vec![edge(1, 1, 3), edge(2, 2, 3)],
        &BTreeMap::from([(1, 152.0), (2, 231.0)]),
        LayerDirection::Right,
    )
    .unwrap();
    let [short, wide, _] = scene.cards() else {
        panic!("expected two departures and one arrival");
    };
    assert!((short.origin[0] - wide.origin[0]).abs() < f64::EPSILON);
    assert!(short.size[0] < wide.size[0]);
    for (card, route) in [short, wide].into_iter().zip(scene.connections()) {
        assert_eq!(card.node.id, route.edge.source);
        let right = card.origin[0] + card.size[0];
        let [first, second, ..] = route.points.as_slice() else {
            panic!("expected the departure stem");
        };
        assert!((first[0] - right).abs() < f64::EPSILON);
        assert!(second[0] > right);
    }
}

#[test]
fn layered_ports_stay_inside_an_upright_card_with_many_arrivals() {
    let nodes = vec![node(1, 0, 0), node(2, 1, 0)];
    let edges = (0..9).map(|id| edge(id, 1, 2)).collect();
    let scene = Scene::layout_layered_in(
        nodes,
        edges,
        &BTreeMap::from([(2, 172.5)]),
        LayerDirection::Right,
    )
    .unwrap();
    let target = &scene.cards()[1];
    assert!((target.size[0] - 172.5).abs() < f64::EPSILON);
    let mut ports: Vec<_> = scene
        .connections()
        .iter()
        .map(|direction| {
            let [x, y] = *direction.points.last().unwrap();
            assert!((x - target.origin[0]).abs() < f64::EPSILON);
            assert!(y > target.origin[1] && y < target.origin[1] + target.size[1]);
            y
        })
        .collect();
    assert_eq!(ports.len(), 9);
    ports.sort_unstable_by(f64::total_cmp);
    for &[left, right] in ports.array_windows() {
        assert!((right - left) * LABEL_MINIMUM_ZOOM >= 4.0);
    }
}

#[test]
fn layered_handles_empty_single_and_loop_only_scenes() {
    let widths = BTreeMap::from([(0, 160.0)]);
    let empty = Scene::layout_layered(vec![], vec![], &widths).unwrap();
    assert_eq!(empty.cards(), []);
    assert_eq!(empty.connections(), []);
    let single = Scene::layout_layered(vec![node(0, 8, 2)], vec![], &widths).unwrap();
    assert_eq!(single.cards()[0].size, [160.0, 49.0]);
    assert_eq!(single.connections(), []);
    let looped = Scene::layout_layered(vec![node(0, 8, 2)], vec![edge(0, 0, 0)], &widths).unwrap();
    let card = &looped.cards()[0];
    let points = &looped.connections()[0].points;
    let bottom = card.origin[1] + card.size[1];
    assert_eq!(points.len(), 4);
    for [x, y] in [points[0], points[3]] {
        assert!(x > card.origin[0] && x < card.origin[0] + card.size[0]);
        assert!((y - bottom).abs() < f64::EPSILON);
    }
    assert!(points[1][1] > bottom && points[2][1] > bottom);
    assert!((points[0][0] - points[3][0]).abs() * LABEL_MINIMUM_ZOOM >= 4.0);
}

#[test]
fn layered_work_limits_fall_back_in_the_requested_direction() {
    let pairs = [
        ((0..257).map(|id| node(id, 0, id)).collect(), vec![]),
        (
            vec![node(0, 0, 0), node(1, 1, 0)],
            (0..2_049).map(|id| edge(id, 0, 1)).collect(),
        ),
        (
            (0..100).map(|id| node(id, id, 0)).collect(),
            (0..99)
                .map(|id| edge(id, id, id + 1))
                .chain((99..149).map(|id| edge(id, 0, 99)))
                .collect(),
        ),
    ];
    for (nodes, edges) in pairs {
        let widths = BTreeMap::new();
        let down = Scene::layout_layered(nodes.clone(), edges.clone(), &widths).unwrap();
        assert_eq!(
            down,
            Scene::layout_top_down(nodes.clone(), edges.clone(), &widths).unwrap()
        );
        let right =
            Scene::layout_layered_in(nodes.clone(), edges.clone(), &widths, LayerDirection::Right)
                .unwrap();
        assert!(right.uses_fixed_order());
        assert_eq!(right.connections().len(), edges.len());
        assert!(right.cards().iter().all(|card| card.size[0] >= 132.0));
        assert_eq!(
            right,
            Scene::layout_layered_in(
                nodes.into_iter().rev().collect(),
                edges.into_iter().rev().collect(),
                &widths,
                LayerDirection::Right,
            )
            .unwrap()
        );
        for connection in right.connections() {
            let [start, .., end] = connection.points.as_slice() else {
                panic!("expected a route")
            };
            let from = right
                .cards()
                .iter()
                .find(|card| card.node.id == connection.edge.source)
                .unwrap();
            let to = right
                .cards()
                .iter()
                .find(|card| card.node.id == connection.edge.target)
                .unwrap();
            assert!(start[1] > from.origin[1] && start[1] < from.origin[1] + from.size[1]);
            assert!(end[1] > to.origin[1] && end[1] < to.origin[1] + to.size[1]);
        }
    }
}

#[test]
fn layered_large_cycle_is_deterministic() {
    let mut nodes: Vec<_> = (0..256).map(|id| node(id, id / 16, id % 16)).collect();
    let mut edges: Vec<_> = (0..256).map(|id| edge(id, id, (id + 1) % 256)).collect();
    let widths = BTreeMap::new();
    let scene = Scene::layout_layered(nodes.clone(), edges.clone(), &widths).unwrap();
    assert!(!scene.uses_fixed_order());
    assert_eq!(scene.connections().len(), 256);
    nodes.reverse();
    edges.reverse();
    assert_eq!(scene, Scene::layout_layered(nodes, edges, &widths).unwrap());
}

#[test]
fn readable_columns_keep_semantic_slots_and_stretch_routes_to_measured_cards() {
    let nodes = vec![node(5, 2, 0), node(1, 1, 0), node(9, 0, 0)];
    let edges = vec![edge(6, 9, 5), edge(17, 1, 5), edge(27, 5, 1)];
    let widths = BTreeMap::from([(1, 318.0), (9, 165.0)]);
    let scene = Scene::layout_readable(nodes.clone(), edges.clone(), &widths).unwrap();
    assert_eq!(
        scene,
        Scene::layout_readable(
            nodes.iter().rev().cloned().collect(),
            edges.iter().rev().cloned().collect(),
            &widths,
        )
        .unwrap()
    );
    for card in scene.cards() {
        assert!(nodes.contains(&card.node));
        if let Some(width) = widths.get(&card.node.id) {
            assert!((card.size[0] - width).abs() < 1e-6);
        }
    }
    for connection in scene.connections() {
        for (id, point) in [
            (connection.edge.source, connection.points[0]),
            (connection.edge.target, *connection.points.last().unwrap()),
        ] {
            let card = scene
                .cards()
                .iter()
                .find(|card| card.node.id == id)
                .unwrap();
            assert!(
                (point[0] - card.origin[0]).abs() < 1e-6
                    || (point[0] - card.origin[0] - card.size[0]).abs() < 1e-6
            );
            assert!(point[1] > card.origin[1] && point[1] < card.origin[1] + card.size[1]);
        }
    }
}

#[test]
fn readable_column_uses_its_widest_measurement_and_bounds_extreme_hints() {
    let widths = BTreeMap::from([(1, 190.0), (3, 475.0), (4, f64::MAX)]);
    let nodes = vec![node(1, 0, 0), node(3, 0, 1), node(4, 1, 0)];
    let scene = Scene::layout_readable(nodes, Vec::new(), &widths).unwrap();
    let [first, second, capped] = scene.cards() else {
        panic!("expected all measured cards");
    };
    for card in [first, second] {
        assert!((card.size[0] - 475.0).abs() < 1e-6);
    }
    assert!((capped.size[0] - 65_536.0).abs() < 1e-6);
}

#[test]
fn readable_layout_disperses_a_crowded_rank_without_changing_its_card_slots() {
    let nodes: Vec<_> = (0..8)
        .map(|id| match id {
            0 => node(id, 0, 0),
            7 => node(id, 2, 0),
            _ => node(id, 1, id - 1),
        })
        .collect();
    let edges: Vec<_> = (0..)
        .zip([
            (0, 3),
            (0, 2),
            (0, 1),
            (1, 6),
            (2, 5),
            (3, 4),
            (3, 6),
            (4, 7),
            (5, 7),
            (6, 7),
        ])
        .map(|(id, (source, target))| edge(id, source, target))
        .collect();
    let scene = Scene::layout_readable(nodes.clone(), edges.clone(), &BTreeMap::new()).unwrap();
    let mut columns: Vec<_> = scene
        .cards()
        .iter()
        .filter(|card| card.node.rank == 1)
        .map(|card| card.origin[0])
        .collect();
    columns.sort_unstable_by(f64::total_cmp);
    columns.dedup_by(|a, b| a.total_cmp(b).is_eq());
    assert_eq!(columns.len(), 3);
    assert_eq!(scene.cards().len(), nodes.len());
    assert!(scene.cards().iter().all(|card| nodes.contains(&card.node)));
    assert_eq!(scene.connections().len(), edges.len());
}

#[test]
fn readable_layout_stacks_sparse_ranks_without_changing_their_semantics() {
    let nodes: Vec<_> = (0..8).map(|id| node(id, id, 0)).collect();
    let edges: Vec<_> = (0..7).map(|id| edge(id, id, id + 1)).collect();
    let scene = Scene::layout_readable(nodes.clone(), edges.clone(), &BTreeMap::new()).unwrap();
    assert_eq!(
        scene,
        Scene::layout_readable(
            nodes.iter().rev().cloned().collect(),
            edges.iter().rev().cloned().collect(),
            &BTreeMap::new(),
        )
        .unwrap()
    );
    let (pairs, remainder) = scene.cards().as_chunks::<2>();
    assert_eq!(remainder, []);
    for (rank, pair) in pairs.iter().enumerate() {
        assert_eq!(pair[0].node, nodes[2 * rank]);
        assert_eq!(pair[1].node, nodes[2 * rank + 1]);
        assert!(pair[0].origin[0].total_cmp(&pair[1].origin[0]).is_eq());
        assert!(pair[0].origin[1].total_cmp(&pair[1].origin[1]).is_ne());
    }
    assert_eq!(scene.connections().len(), edges.len());
}

#[test]
fn readable_small_cycles_put_the_return_and_forward_arcs_on_opposite_banks() {
    let nodes = vec![node(9, 2, 2), node(5, 2, 1), node(1, 2, 0)];
    let edges = vec![edge(6, 1, 9), edge(17, 9, 5), edge(27, 5, 1)];
    let scene = Scene::layout_readable(nodes.clone(), edges.clone(), &BTreeMap::new()).unwrap();
    let without_rings =
        Scene::layout_with_ring_option(nodes, edges, &BTreeMap::new(), false).unwrap();
    assert_ne!(scene.connections(), without_rings.connections());
    let left = scene.cards()[0].origin[0];
    let right = left + scene.cards()[0].size[0];
    let [first, second, returning] = scene.connections() else {
        panic!("the ring uses all three edges");
    };
    assert!(first.points.iter().any(|point| point[0] > right));
    assert!(second.points.iter().any(|point| point[0] > right));
    assert!(returning.points.iter().any(|point| point[0] < left));
}

#[test]
fn four_card_cycle_uses_directed_order_and_a_separate_return() {
    let scene = Scene::layout_readable(
        vec![node(3, 1, 0), node(1, 1, 1), node(4, 1, 2), node(2, 1, 3)],
        vec![edge(1, 3, 1), edge(2, 1, 2), edge(3, 2, 4), edge(4, 4, 3)],
        &BTreeMap::new(),
    )
    .unwrap();
    let mut cards: Vec<_> = scene.cards().iter().collect();
    cards.sort_unstable_by(|a, b| a.origin[1].total_cmp(&b.origin[1]));
    assert_eq!(
        cards.iter().map(|card| card.node.id).collect::<Vec<_>>(),
        [3, 1, 2, 4]
    );
    let left = cards[0].origin[0];
    let right = left + cards[0].size[0];
    assert!(
        scene.connections()[..3]
            .iter()
            .all(|edge| edge.points.iter().any(|point| point[0] > right))
    );
    assert!(
        scene.connections()[3]
            .points
            .iter()
            .any(|point| point[0] < left)
    );
}

#[test]
fn a_shared_trunk_preserves_its_individual_branch_hits() {
    let nodes = vec![node(0, 0, 0), node(1, 1, 0), node(2, 1, 1), node(3, 1, 2)];
    let edges = vec![edge(10, 0, 1), edge(11, 0, 2), edge(12, 0, 3)];
    let mut scene = Scene::layout_readable(nodes.clone(), edges.clone(), &BTreeMap::new()).unwrap();
    let mut reversed = Scene::layout_readable(
        nodes.into_iter().rev().collect(),
        edges.into_iter().rev().collect(),
        &BTreeMap::new(),
    )
    .unwrap();
    let branches = scene.bundle_directions();
    assert_eq!(branches, reversed.bundle_directions());
    assert_eq!(scene, reversed);
    assert!(branches.len() >= 2);
    let direction = branches[0].edge;
    let connection = scene
        .connections()
        .iter()
        .find(|path| path.edge.id == direction)
        .unwrap();
    let midpoint =
        |a: [f64; 2], b: [f64; 2]| [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
    let map = MapView::default();
    let trunk = midpoint(connection.points[0], connection.points[1]);
    let (_, hits) = map.hit_filtered(&scene, trunk, &BTreeSet::new());
    assert_eq!(
        hits,
        branches
            .iter()
            .map(|branch| branch.edge)
            .collect::<Vec<_>>()
    );
    for branch in branches {
        let connection = scene
            .connections()
            .iter()
            .find(|path| path.edge.id == branch.edge)
            .unwrap();
        let last = connection.points.len() - 1;
        let point = midpoint(connection.points[last - 1], connection.points[last]);
        assert_eq!(
            map.hit_filtered(&scene, point, &BTreeSet::new()).1,
            [branch.edge]
        );
        assert!(
            !map.hit_filtered(&scene, point, &BTreeSet::from([branch.edge]))
                .1
                .contains(&branch.edge)
        );
    }
}

#[test]
fn shuffled_projections_keep_slots_lanes_handles_and_paths() {
    let nodes = vec![
        node(70, 2, 0),
        node(12, 0, 0),
        node(31, 0, 2),
        node(54, 1, 0),
    ];
    let edges = vec![
        edge(8, 12, 70),
        edge(9, 70, 12),
        edge(5, 12, 70),
        edge(2, 12, 12),
        edge(3, 12, 31),
    ];
    let scene = Scene::layout_fixed(nodes.clone(), edges.clone()).unwrap();
    assert_eq!(
        scene,
        Scene::layout_fixed(
            nodes.into_iter().rev().collect(),
            edges.into_iter().rev().collect()
        )
        .unwrap()
    );
    assert_eq!(
        scene
            .cards()
            .iter()
            .map(|card| (card.node.id, card.node.rank, card.node.ordinal))
            .collect::<Vec<_>>(),
        [(12, 0, 0), (31, 0, 2), (54, 1, 0), (70, 2, 0)]
    );
    let connections = scene.connections();
    assert_eq!(
        connections
            .iter()
            .map(|row| row.edge.id)
            .collect::<Vec<_>>(),
        [2, 3, 5, 8, 9]
    );
    assert_ne!(connections[2].points, connections[3].points);
    let intermediate = &scene.cards()[2];
    for edge in &connections[2..] {
        let [start, end] = [edge.points[2], edge.points[3]];
        assert!(start[0].min(end[0]) < intermediate.origin[0]);
        assert!(start[0].max(end[0]) > intermediate.origin[0] + intermediate.size[0]);
        assert!(start[1] < intermediate.origin[1]);
    }
}

#[test]
fn fixed_long_edges_departing_from_different_columns_use_distinct_aisles() {
    let scene = Scene::layout_fixed(
        vec![node(1, 0, 1), node(2, 1, 1), node(3, 3, 0), node(4, 4, 0)],
        vec![edge(10, 1, 3), edge(11, 2, 4)],
    )
    .unwrap();
    let [first, second] = scene.connections() else {
        panic!("expected two connections")
    };
    let y = |connection: &gosanja_viewer_map_scene::Connection| connection.points[2][1];
    assert!((y(first) - y(second)).abs() >= MINIMUM_LANE_PITCH - 1e-6);
}

#[test]
fn crowded_parallel_ports_keep_their_spacing_and_touch_the_cards() {
    let scene = Scene::layout(
        vec![node(71, 0, 0), node(90, 1, 0)],
        (0..20).map(|id| edge(id, 71, 90)).collect(),
    )
    .unwrap();
    let [source, target] = scene.cards() else {
        panic!("expected two cards")
    };
    let mut ordinates = Vec::new();
    for connection in scene.connections() {
        let start = connection.points[0];
        let end = *connection.points.last().unwrap();
        assert!((start[0] - source.origin[0] - source.size[0]).abs() < 1e-6);
        assert!((end[0] - target.origin[0]).abs() < 1e-6);
        assert!(start[1] > source.origin[1] && start[1] < source.origin[1] + source.size[1]);
        assert!(end[1] > target.origin[1] && end[1] < target.origin[1] + target.size[1]);
        ordinates.push(start[1]);
    }
    assert_eq!(ordinates.len(), 20);
    ordinates.sort_unstable_by(f64::total_cmp);
    for [a, b] in ordinates.array_windows() {
        assert!(b - a >= MINIMUM_LANE_PITCH - 1e-6);
    }
}

#[test]
fn readable_keeps_the_plain_route_when_ring_arcs_add_crossings() {
    let nodes: Vec<_> = (0_u32..)
        .zip([0, 0, 0, 1, 1, 1, 2, 2])
        .map(|(id, rank)| node(id, rank, id))
        .collect();
    let edges: Vec<_> = (0_u32..)
        .zip([
            (0, 1),
            (1, 0),
            (0, 2),
            (0, 5),
            (0, 7),
            (1, 2),
            (2, 4),
            (2, 6),
            (3, 4),
        ])
        .map(|(id, (source, target))| edge(id, source, target))
        .collect();
    let widths = BTreeMap::new();
    let readable = Scene::layout_readable(nodes.clone(), edges.clone(), &widths).unwrap();
    let plain = Scene::layout_with_ring_option(nodes, edges, &widths, false).unwrap();
    assert_eq!(readable.connections(), plain.connections());
}

#[test]
fn top_down_spreads_a_large_cycle_across_four_rows_inside_its_semantic_rank() {
    let nodes: Vec<_> = (0..6).map(|id| node(id, u32::from(id == 5), id)).collect();
    let edges: Vec<_> = (0..5)
        .map(|id| edge(id, id, (id + 1) % 5))
        .chain([edge(5, 0, 5)])
        .collect();
    let scene = Scene::layout_top_down(nodes, edges, &BTreeMap::new()).unwrap();
    let mut rows: Vec<_> = scene.cards()[..5]
        .iter()
        .map(|card| {
            assert_eq!(card.node.rank, 0);
            assert!(card.origin[1] < scene.cards()[5].origin[1]);
            card.origin[1]
        })
        .collect();
    rows.sort_unstable_by(f64::total_cmp);
    rows.dedup_by(|a, b| a.total_cmp(b).is_eq());
    assert_eq!(rows.len(), 4);
    let forward = scene.connections()[..5]
        .iter()
        .filter(|path| {
            let [previous, end] = path.points.last_chunk::<2>().unwrap();
            previous[1] < end[1]
        })
        .count();
    assert_eq!(forward, 3);
}

#[test]
fn top_down_independent_parallel_ports_keep_four_css_pixels_at_fit() {
    let scene = Scene::layout_top_down(
        vec![node(0, 0, 0), node(1, 0, 1), node(2, 1, 0)],
        vec![edge(0, 0, 1), edge(1, 1, 0), edge(2, 0, 2)],
        &BTreeMap::from([(0, 280.0), (1, 260.0)]),
    )
    .unwrap();
    let [first, second, target] = scene.cards() else {
        panic!("three nodes must retain their cards");
    };
    assert!(first.origin[1] + first.size[1] < target.origin[1]);
    assert!((first.size[1] - 49.0).abs() < 1e-6);
    assert!(first.size[0] >= 280.0 - 1e-6);
    let [out, back, down] = scene.connections() else {
        panic!("each direction must retain its path");
    };
    let first_in = back.points.last().unwrap()[0];
    let second_in = out.points.last().unwrap()[0];
    assert!((first_in - out.points[0][0]) * LABEL_MINIMUM_ZOOM >= 4.0);
    assert!((second_in - back.points[0][0]) * LABEL_MINIMUM_ZOOM >= 4.0);
    assert_eq!(out.points[..2], down.points[..2]);
    assert!((second.origin[1] - first.origin[1]).abs() < 1e-6);
}

#[test]
fn dense_and_parallel_scopes_keep_the_fixed_order() {
    let nodes: Vec<_> = (0..24).map(|id| node(id, id % 3, id / 3)).collect();
    let edges: Vec<_> = (0..552)
        .map(|id| {
            let from = id / 23;
            edge(id, from, (from + 1 + id % 23) % 24)
        })
        .collect();
    assert_eq!(
        Scene::layout(nodes.clone(), edges.clone()).unwrap(),
        Scene::layout_fixed(nodes.clone(), edges).unwrap()
    );
    let parallel: Vec<_> = (0..1885).map(|id| edge(id, 0, 2)).collect();
    assert_eq!(
        Scene::layout(nodes.clone(), parallel.clone()).unwrap(),
        Scene::layout_fixed(nodes, parallel).unwrap()
    );
}

#[test]
fn selection_uses_card_ids_and_edge_distance_in_viewport_pixels() {
    let scene = Scene::layout(
        vec![node(71, 0, 0), node(90, 1, 0)],
        vec![edge(5, 71, 90), edge(7, 71, 90)],
    )
    .unwrap();
    let mut view = MapView::default();
    let anchor = [50.0, 25.0];
    view.camera.zoom_at(anchor, 2.0);
    view.camera.pan([47.0, 12.0]);
    assert_eq!(view.camera.viewport_point(anchor), [97.0, 37.0]);
    assert_eq!(view.pick(&scene, [97.0, 37.0]), Some(Selection::Card(71)));
    let [start, end] = [
        scene.connections()[1].points[0],
        scene.connections()[1].points[1],
    ];
    let port = view
        .camera
        .viewport_point([f64::midpoint(start[0], end[0]), start[1]]);
    assert_eq!(view.pick(&scene, port), Some(Selection::Edge(7)));
    assert_eq!(view.selection(), Some(Selection::Edge(7)));
    assert!(!view.select(&scene, Some(Selection::Edge(900))));
    assert!(view.select(&scene, Some(Selection::Card(90))));
    assert!(view.center_card(&scene, 90, [600.0, 350.0]));
    assert_eq!(view.hit(&scene, [300.0, 175.0]), Some(Selection::Card(90)));
    assert_eq!(view.pick(&scene, [f64::NAN, 0.0]), None);
}

#[test]
fn rejects_ambiguous_or_missing_handles() {
    assert_eq!(
        Scene::layout(vec![node(1, 2, 3), node(2, 2, 3)], vec![]),
        Err(LayoutError::DuplicateSlot {
            rank: 2,
            ordinal: 3
        })
    );
    assert_eq!(
        Scene::layout(vec![node(1, 2, 3), node(1, 2, 4)], vec![]),
        Err(LayoutError::DuplicateNode(1))
    );
    assert_eq!(
        Scene::layout(vec![node(1, 2, 3)], vec![edge(9, 1, 2)]),
        Err(LayoutError::MissingEndpoint { edge: 9, node: 2 })
    );
    assert_eq!(
        Scene::layout(vec![node(1, 2, 3)], vec![edge(8, 1, 1), edge(8, 1, 1)]),
        Err(LayoutError::DuplicateEdge(8))
    );
    let ambiguous = vec![edge(8, 1, 2), edge(8, 1, 1)];
    for edges in [ambiguous.clone(), ambiguous.into_iter().rev().collect()] {
        assert_eq!(
            Scene::layout(vec![node(1, 2, 3)], edges),
            Err(LayoutError::DuplicateEdge(8))
        );
    }
}
