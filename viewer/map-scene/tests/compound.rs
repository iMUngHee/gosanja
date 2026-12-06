use gosanja_viewer_map_scene::{
    CompoundDirection, CompoundError, CompoundInput, CompoundItem, CompoundOptions, CompoundScene,
    CompoundView, LabelSize, LayerDirection, Pin, PlacedItem,
};

fn item(id: u32, parent: Option<u32>, container: bool) -> CompoundItem {
    CompoundItem {
        id,
        parent,
        container,
        rank: 0,
        ordinal: id,
        label: format!("module_{id:02}"),
        kind: if container { "directory" } else { "module" }.into(),
        language: "rust".into(),
        width: None,
        files: 1,
        definitions: 7,
    }
}

fn direction(id: u32, from: u32, to: u32) -> CompoundDirection {
    CompoundDirection {
        id,
        from,
        to,
        count: 1,
        style_group: 0,
    }
}

fn pin(id: u32, origin: [f64; 2]) -> Pin {
    Pin { id, origin }
}

#[test]
fn ordered_root_reserves_nine_disjoint_bands_without_directions() {
    let mut items = Vec::new();
    for rank in 0..9 {
        let id = 90 - rank;
        items.push(CompoundItem {
            rank,
            ..item(id, None, true)
        });
        items.push(item(rank, Some(id), false));
    }
    let scene = CompoundScene::layout_with(
        CompoundInput {
            items,
            ..CompoundInput::default()
        },
        CompoundOptions {
            ordered_root: true,
            ..CompoundOptions::default()
        },
    )
    .unwrap();
    let mut bands: Vec<_> = scene
        .items()
        .iter()
        .filter(|item| item.depth == 0)
        .collect();
    bands.sort_by_key(|item| item.rank);
    assert_eq!(bands.len(), 9);
    assert_eq!(
        bands.iter().map(|item| item.item.id).collect::<Vec<_>>(),
        (82..=90).rev().collect::<Vec<_>>()
    );
    for [above, below] in bands.array_windows() {
        assert!(above.bounds.max[1] < below.bounds.min[1]);
    }
}

#[test]
fn a_shared_lateral_entry_reaches_the_first_target_without_backtracking() {
    let input = CompoundInput {
        items: vec![
            item(0, None, true),
            item(1, Some(0), false),
            item(2, None, true),
            item(3, Some(2), false),
            item(4, Some(2), false),
            item(5, Some(2), false),
            item(6, Some(2), false),
        ],
        directions: [
            (1, 4, 27),
            (1, 5, 707),
            (3, 4, 182),
            (3, 5, 319),
            (3, 6, 60),
            (4, 5, 4546),
            (6, 5, 31),
        ]
        .into_iter()
        .enumerate()
        .map(|(id, (from, to, count))| CompoundDirection {
            count,
            ..direction(u32::try_from(id).unwrap(), from, to)
        })
        .collect(),
        ..CompoundInput::default()
    };
    for (flow, axis) in [(LayerDirection::Down, 1), (LayerDirection::Right, 0)] {
        let labels = [32.0, 42.0, 42.0, 42.0, 32.0, 62.0, 32.0]
            .into_iter()
            .zip(0..)
            .map(|(width, id)| (id, LabelSize::Measured([width, 23.0])))
            .collect();
        let scene = CompoundScene::layout_with(
            CompoundInput {
                flow,
                ..input.clone()
            },
            CompoundOptions {
                labels,
                inline_labels: true,
                ..CompoundOptions::default()
            },
        )
        .unwrap();
        let core = &scene.routes()[0];
        let schema = &scene.routes()[1];
        assert!(
            core.strokes
                .iter()
                .any(|stroke| schema.strokes.contains(stroke))
        );
        for pair in core.points.array_windows::<2>() {
            assert!(
                pair[0][axis] <= pair[1][axis],
                "{flow:?} route retraces the corridor: {:?}",
                core.points
            );
        }
        let labels = scene
            .routes()
            .iter()
            .map(|route| (route.direction.id, route.label.unwrap()));
        let requested = scene.requested_labels(&[0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(requested.len(), 7, "{flow:?} placed {requested:?}");
        let common = scene
            .items()
            .iter()
            .find(|item| item.item.id == 2)
            .unwrap()
            .bounds;
        for (id, label) in labels.chain(requested) {
            if flow == LayerDirection::Right {
                assert!(label.bounds.contains(label.attach), "{label:?}");
                if id >= 2 {
                    assert!(common.contains(label.bounds.min), "{label:?}");
                    assert!(common.contains(label.bounds.max), "{label:?}");
                }
            }
            for group in scene.items().iter().filter(|item| item.item.container) {
                let bounds = group.bounds;
                for border_axis in 0..2 {
                    let across = 1 - border_axis;
                    for border in [bounds.min[border_axis], bounds.max[border_axis]] {
                        let crosses = label.bounds.min[border_axis] < border
                            && border < label.bounds.max[border_axis]
                            && label.bounds.min[across] < bounds.max[across]
                            && bounds.min[across] < label.bounds.max[across];
                        assert!(!crosses, "{flow:?} label covers a group border: {label:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn measured_labels_reserve_their_extent_and_omitted_labels_are_not_missing() {
    let input = CompoundInput {
        items: vec![item(1, None, false), item(2, None, false)],
        directions: vec![
            direction(10, 1, 2),
            direction(11, 1, 2),
            CompoundDirection {
                count: 10_000,
                ..direction(12, 1, 2)
            },
        ],
        ..CompoundInput::default()
    };
    let options = |size| CompoundOptions {
        labels: [(10, LabelSize::Measured(size)), (11, LabelSize::Omit)].into(),
        ..CompoundOptions::default()
    };
    let scene = CompoundScene::layout_with(input.clone(), options([114.0, 24.0])).unwrap();
    let label = scene.routes()[0].label.unwrap();
    assert_eq!(label.bounds.size(), [114.0, 24.0]);
    assert!(scene.bounds().contains(label.bounds.max));
    assert!(scene.routes()[1].label.is_none());
    assert_eq!(scene.routes()[2].label.unwrap().bounds.size(), [47.0, 16.0]);
    assert_eq!(
        CompoundView::default().focus(&scene).unplaced_labels,
        Vec::<u32>::new()
    );
    for size in [[f64::NAN, 10.0], [0.0, 10.0], [10.0, 65_537.0]] {
        assert_eq!(
            CompoundScene::layout_with(input.clone(), options(size)),
            Err(CompoundError::InvalidGraph(10))
        );
    }
}

#[test]
fn measured_labels_stay_on_branches_that_share_an_arrival() {
    let scene = CompoundScene::layout_with(
        CompoundInput {
            items: (1..=3).map(|id| item(id, None, false)).collect(),
            directions: vec![
                direction(10, 1, 3),
                direction(11, 2, 3),
                direction(12, 1, 3),
            ],
            ..CompoundInput::default()
        },
        CompoundOptions {
            labels: [
                (10, LabelSize::Measured([76.0, 27.0])),
                (11, LabelSize::Measured([76.0, 27.0])),
                (12, LabelSize::Omit),
            ]
            .into(),
            ..CompoundOptions::default()
        },
    )
    .unwrap();
    assert_eq!(scene.arrivals().len(), 1);
    assert_eq!(scene.arrivals()[0].members, [10, 11, 12]);
    let first = scene.routes()[0].label.unwrap();
    let second = scene.routes()[1].label.unwrap();
    assert!(first.bounds.contains(first.attach));
    assert!(second.bounds.contains(second.attach));
    assert!(first.bounds.max[0] < second.bounds.min[0]);
}

#[test]
fn contains_nested_groups_and_preserves_upright_cards_in_both_flows() {
    let mut input = CompoundInput {
        items: vec![
            item(1, None, true),
            item(2, Some(1), true),
            item(3, Some(2), false),
            item(4, Some(2), false),
            item(5, None, true),
            item(6, Some(5), false),
        ],
        directions: vec![direction(1, 3, 4), direction(2, 4, 6)],
        ..CompoundInput::default()
    };
    for flow in [LayerDirection::Down, LayerDirection::Right] {
        input.flow = flow;
        let scene = CompoundScene::layout(input.clone()).unwrap();
        let placed = scene.items();
        assert_eq!(placed[2].bounds.size(), [156.0, 54.0]);
        assert_eq!(placed[2].depth, 2);
        assert!(placed[1].bounds.contains(placed[2].bounds.min));
        assert!(placed[0].bounds.contains(placed[1].bounds.max));
        assert!(placed[1].hit_box().max[1] < placed[2].bounds.min[1]);
        assert_eq!(placed[2].rank, 0);
        assert_eq!(placed[3].rank, 1);
        assert_eq!(scene.directions(), &input.directions);
    }
}

#[test]
fn pin_is_exact_conflicts_are_typed_and_a_nearby_drop_is_available() {
    let input = CompoundInput {
        items: (1..=3).map(|id| item(id, None, false)).collect(),
        ..CompoundInput::default()
    };
    let default = CompoundScene::layout(input.clone()).unwrap();
    let original = default.items()[0].bounds.min;
    let other = default.items()[1].bounds.min;
    let far = default.items()[2].bounds.min;
    let pinned = CompoundScene::layout(CompoundInput {
        pins: vec![pin(1, [0.0, 20.0])],
        ..input.clone()
    })
    .unwrap();
    assert_eq!(pinned.items()[0].bounds.min, [0.0, 20.0]);
    assert_eq!(pinned.items()[2].bounds.min, far);
    assert_eq!(pinned.items()[0].rank, default.items()[0].rank);
    assert!(pinned.items()[0].pinned);
    assert_eq!(
        CompoundScene::layout(CompoundInput {
            pins: vec![pin(1, other), pin(2, other)],
            ..input.clone()
        })
        .unwrap_err(),
        CompoundError::PinConflict {
            first: 2,
            second: 1
        },
    );
    let proposed = default.nearest_pin(1, other).unwrap();
    assert_eq!(proposed.origin, [other[0], other[1] - 74.0]);
    let moved = CompoundScene::layout(CompoundInput {
        pins: vec![proposed],
        ..input.clone()
    })
    .unwrap();
    assert_eq!(moved.items()[0].bounds.min, proposed.origin);
    assert_eq!(moved.items()[1].bounds.min, other);
    assert_eq!(CompoundScene::layout(input).unwrap(), default);
    assert_eq!(default.items()[0].bounds.min, original);
}

#[test]
fn a_fixed_child_only_moves_its_unpinned_container_border() {
    let input = CompoundInput {
        items: vec![
            item(1, None, true),
            item(2, Some(1), false),
            item(3, Some(1), false),
        ],
        ..CompoundInput::default()
    };
    let default = CompoundScene::layout(input.clone()).unwrap();
    let moved = CompoundScene::layout(CompoundInput {
        pins: vec![pin(2, [-100.0, -80.0])],
        ..input.clone()
    })
    .unwrap();
    assert_eq!(moved.items()[1].bounds.min, [-100.0, -80.0]);
    assert_eq!(moved.items()[0].bounds.min, [-120.0, -124.0]);
    assert_eq!(moved.items()[2].bounds.min, default.items()[2].bounds.min);
    assert_eq!(
        CompoundScene::layout(CompoundInput {
            pins: vec![pin(1, [0.0, 0.0]), pin(2, [-100.0, -80.0])],
            ..input
        })
        .unwrap_err(),
        CompoundError::PinConflict {
            first: 1,
            second: 2
        },
    );
}

#[test]
fn rejects_cycles_and_missing_direction_endpoints() {
    let input = CompoundInput {
        items: vec![item(1, Some(2), true), item(2, Some(1), true)],
        ..CompoundInput::default()
    };
    assert_eq!(
        CompoundScene::layout(input).unwrap_err(),
        CompoundError::InvalidGraph(1)
    );
    let input = CompoundInput {
        items: vec![item(1, None, false)],
        directions: vec![direction(20, 1, 8)],
        ..CompoundInput::default()
    };
    assert_eq!(
        CompoundScene::layout(input).unwrap_err(),
        CompoundError::InvalidGraph(20)
    );
}

#[test]
fn nested_paths_cross_only_the_borders_between_the_actual_endpoints() {
    let input = CompoundInput {
        items: vec![
            item(1, None, true),
            item(2, Some(1), true),
            item(3, Some(2), false),
            item(4, None, true),
            item(5, Some(4), false),
            item(6, Some(4), false),
        ],
        directions: vec![
            direction(10, 3, 5),
            direction(11, 3, 6),
            direction(12, 5, 2),
        ],
        ..CompoundInput::default()
    };
    let scene = CompoundScene::layout(input).unwrap();
    let first = &scene.routes()[0];
    assert_eq!(first.borders, scene.routes()[1].borders);
    assert_eq!(
        first
            .borders
            .iter()
            .map(|port| port.container)
            .collect::<Vec<_>>(),
        [2, 1, 4]
    );
    let from = &scene.items()[2];
    let to = &scene.items()[4];
    assert!(from.bounds.contains(first.points[0]));
    assert!(to.bounds.contains(*first.points.last().unwrap()));
    for port in &first.borders {
        let container = scene
            .items()
            .iter()
            .find(|i| i.item.id == port.container)
            .unwrap();
        assert!(container.bounds.contains(port.point));
        assert!(
            port.point[0].total_cmp(&container.bounds.min[0]).is_eq()
                || port.point[0].total_cmp(&container.bounds.max[0]).is_eq()
        );
    }
    assert_eq!(
        scene.routes()[2]
            .borders
            .iter()
            .map(|p| p.container)
            .collect::<Vec<_>>(),
        [4, 1]
    );
}

#[test]
fn strokes_keep_real_members_and_coalesce_a_shared_arrival() {
    let input = CompoundInput {
        items: (1..=4).map(|id| item(id, None, false)).collect(),
        directions: vec![direction(4, 1, 3), direction(5, 2, 3), direction(6, 3, 4)],
        ..CompoundInput::default()
    };
    let scene = CompoundScene::layout(input.clone()).unwrap();
    let heads: Vec<_> = scene
        .arrivals()
        .iter()
        .filter(|head| head.target == 3)
        .collect();
    assert_eq!(heads.len(), 1);
    assert_eq!(heads[0].members, [4, 5]);
    assert_eq!(heads[0].direction, [0.0, 1.0]);
    assert!(
        scene
            .strokes()
            .iter()
            .any(|stroke| stroke.members == [4, 5])
    );
    assert!(
        scene
            .strokes()
            .iter()
            .any(|stroke| stroke.control.is_some())
    );
    let mut reordered = input;
    reordered.items.reverse();
    reordered.directions.reverse();
    assert_eq!(scene, CompoundScene::layout(reordered).unwrap());
}

#[test]
fn nearby_styles_do_not_lose_their_own_heads_or_members() {
    let input = CompoundInput {
        items: (1..=3).map(|id| item(id, None, false)).collect(),
        directions: vec![
            direction(7, 1, 3),
            CompoundDirection {
                style_group: 1,
                ..direction(8, 2, 3)
            },
        ],
        ..CompoundInput::default()
    };
    let scene = CompoundScene::layout(input).unwrap();
    let arrivals: Vec<_> = scene
        .arrivals()
        .iter()
        .filter(|head| head.target == 3)
        .collect();
    assert_eq!(arrivals.len(), 2);
    assert_ne!(arrivals[0].style_group, arrivals[1].style_group);
    assert!(
        scene
            .strokes()
            .iter()
            .all(|stroke| stroke.members.len() == 1)
    );
}

#[test]
fn a_shared_departure_and_a_shared_arrival_preserve_only_the_three_real_paths() {
    let scene = CompoundScene::layout(CompoundInput {
        items: (1..=4).map(|id| item(id, None, false)).collect(),
        directions: vec![direction(7, 1, 3), direction(8, 1, 4), direction(9, 2, 4)],
        ..CompoundInput::default()
    })
    .unwrap();
    let routes = scene.routes();
    for route in routes {
        let id = route.direction.id;
        assert!(
            route
                .strokes
                .iter()
                .all(|&i| scene.strokes()[i].members.contains(&id))
        );
    }
    assert!(scene.strokes().iter().any(|s| s.members == [7, 8]));
    assert!(scene.strokes().iter().any(|s| s.members == [8, 9]));
    assert!(
        !scene
            .strokes()
            .iter()
            .any(|s| s.members.contains(&7) && s.members.contains(&9))
    );
    assert_eq!(scene.arrivals()[routes[1].arrival].members, [8, 9]);
}

#[test]
fn every_count_has_an_anchor_in_a_small_scope_with_crowded_ports() {
    let pairs = [
        (2, 6),
        (0, 4),
        (2, 3),
        (2, 3),
        (0, 6),
        (2, 6),
        (0, 4),
        (1, 2),
        (2, 2),
        (3, 2),
        (3, 5),
    ];
    let counts = [5, 5, 120, 120, 120, 120, 5, 120, 120, 10_000, 5];
    let scene = CompoundScene::layout(CompoundInput {
        items: (0..7).map(|id| item(id, None, false)).collect(),
        directions: (0..)
            .zip(pairs)
            .zip(counts)
            .map(|((id, (from, to)), count)| CompoundDirection {
                count,
                ..direction(id, from, to)
            })
            .collect(),
        flow: LayerDirection::Right,
        ..CompoundInput::default()
    })
    .unwrap();
    let mut labels = Vec::new();
    for route in scene.routes() {
        let anchor = route
            .label
            .unwrap_or_else(|| panic!("missing label: {route:?}"));
        assert!(scene.bounds().contains(anchor.bounds.min));
        assert!(scene.bounds().contains(anchor.bounds.max));
        assert!(scene.bounds().contains(anchor.attach));
        for other in scene
            .items()
            .iter()
            .map(PlacedItem::hit_box)
            .chain(labels.iter().copied())
        {
            assert!(
                (0..2).any(|i| anchor.bounds.min[i] >= other.max[i]
                    || other.min[i] >= anchor.bounds.max[i])
            );
        }
        labels.push(anchor.bounds);
    }
}

#[test]
fn pinned_obstacle_detours_a_dependency_without_touching_the_card() {
    let input = CompoundInput {
        items: (1..=3).map(|id| item(id, None, false)).collect(),
        directions: vec![direction(4, 1, 2)],
        ..CompoundInput::default()
    };
    let default = CompoundScene::layout(input.clone()).unwrap();
    let direct = &default.routes()[0];
    let from = direct.points[0];
    let to = *direct.points.last().unwrap();
    let origin = [from[0] - 78.0, f64::midpoint(from[1], to[1]) - 27.0];
    let scene = CompoundScene::layout(CompoundInput {
        pins: vec![pin(3, origin)],
        ..input.clone()
    })
    .unwrap();
    let obstacle = scene.items()[2].bounds;
    assert_eq!(obstacle.min, origin);
    let routed = &scene.routes()[0];
    assert_eq!(routed.direction, direct.direction);
    assert_ne!(routed.points, direct.points);
    for [a, b] in routed.points.array_windows::<2>() {
        let penetrates = (0..2).all(|axis| {
            a[axis].min(b[axis]) < obstacle.max[axis] + 8.0
                && a[axis].max(b[axis]) > obstacle.min[axis] - 8.0
        });
        assert!(
            !penetrates,
            "{a:?} to {b:?} enters the card clearance of {obstacle:?}"
        );
    }
    assert_eq!(CompoundScene::layout(input).unwrap(), default);
}

#[test]
fn camera_fit_minimap_and_directional_focus_are_independent_of_geometry() {
    use gosanja_viewer_map_scene::{
        CompoundView, DirectionEmphasis, ItemEmphasis, SceneHit, Selection,
    };
    let input = CompoundInput {
        items: (1..=4).map(|id| item(id, None, false)).collect(),
        directions: vec![
            direction(4, 1, 3),
            direction(5, 2, 3),
            direction(6, 3, 4),
            direction(7, 3, 3),
        ],
        ..CompoundInput::default()
    };
    let scene = CompoundScene::layout(input).unwrap();
    let mut view = CompoundView::default();
    let viewport = [800.0, 900.0];
    assert!(view.fit(&scene, viewport));
    assert!(view.camera().zoom().total_cmp(&1.0).is_eq());
    assert!(
        !view
            .overview(&scene, viewport, [160.0, 112.0])
            .unwrap()
            .show
    );
    view.pan([800.0, 0.0]);
    let outside = view.overview(&scene, viewport, [160.0, 112.0]).unwrap();
    assert!(outside.show);
    assert!(outside.viewport.is_none());
    assert!(view.fit(&scene, viewport));
    let center = scene.items()[2].bounds.min;
    let [tx, ty] = view.camera().offset();
    assert_eq!(
        view.pick(&scene, [center[0] + tx + 10.0, center[1] + ty + 10.0]),
        Some(SceneHit::Item(3))
    );
    assert_eq!(view.selection(), Some(Selection::Card(3)));
    let focus = view.focus(&scene);
    assert_eq!(
        focus.items,
        [
            ItemEmphasis::Neighbour,
            ItemEmphasis::Neighbour,
            ItemEmphasis::Selected,
            ItemEmphasis::Neighbour
        ]
    );
    assert_eq!(
        focus.directions,
        [
            DirectionEmphasis::Incoming,
            DirectionEmphasis::Incoming,
            DirectionEmphasis::Outgoing,
            DirectionEmphasis::Both
        ]
    );
    view.set_hidden_edges([4]);
    assert_eq!(view.focus(&scene).directions[0], DirectionEmphasis::Hidden);
    view.zoom_at([400.0, 450.0], 3.0);
    assert!(
        view.overview(&scene, viewport, [160.0, 112.0])
            .unwrap()
            .show
    );
    let original = view.overview(&scene, viewport, [160.0, 112.0]).unwrap();
    view.pan([80.0, 140.0]);
    let panned = view.overview(&scene, viewport, [160.0, 112.0]).unwrap();
    assert_ne!(original.viewport, panned.viewport);
    assert_eq!(original.offset, panned.offset);
}

#[test]
fn selecting_a_group_highlights_only_dependencies_crossing_its_boundary() {
    use gosanja_viewer_map_scene::{CompoundView, DirectionEmphasis, ItemEmphasis, Selection};
    let scene = CompoundScene::layout(CompoundInput {
        items: vec![
            item(1, None, true),
            item(2, Some(1), false),
            item(3, Some(1), false),
            item(4, None, false),
        ],
        directions: vec![
            direction(10, 2, 3),
            direction(11, 3, 4),
            direction(12, 4, 2),
        ],
        ..CompoundInput::default()
    })
    .unwrap();
    let mut view = CompoundView::default();
    assert!(view.select(&scene, Some(Selection::Card(1))));
    let focus = view.focus(&scene);
    assert_eq!(
        focus.items,
        [
            ItemEmphasis::Selected,
            ItemEmphasis::Other,
            ItemEmphasis::Other,
            ItemEmphasis::Neighbour
        ]
    );
    assert_eq!(
        focus.directions,
        [
            DirectionEmphasis::Other,
            DirectionEmphasis::Outgoing,
            DirectionEmphasis::Incoming
        ]
    );
}

#[test]
fn a_dense_scene_attempts_its_requested_count_labels() {
    let scene = CompoundScene::layout(CompoundInput {
        items: vec![item(1, None, false), item(2, None, false)],
        directions: (0..129).map(|id| direction(id, 1, 2)).collect(),
        ..CompoundInput::default()
    })
    .unwrap();
    assert!(scene.routes().iter().all(|route| route.label.is_none()));
    let placed = scene.requested_labels(&[128]);
    assert_eq!(placed.len(), 1);
    assert_eq!(placed[0].0, 128);
    assert!(scene.routes().iter().all(|route| route.label.is_none()));
}

#[test]
fn requested_counts_reserve_the_margin_for_sparse_scenes() {
    let cards = [1, 2].map(|id| CompoundItem {
        width: Some(2000.0),
        ..item(id, None, false)
    });
    for count in [12, 13] {
        let scene = CompoundScene::layout_with(
            CompoundInput {
                items: cards.to_vec(),
                directions: (0..count).map(|id| direction(id, 1, 2)).collect(),
                ..CompoundInput::default()
            },
            CompoundOptions {
                labels: [(0, LabelSize::Measured([300.0, 400.0]))].into(),
                ..CompoundOptions::default()
            },
        )
        .unwrap();
        let placed = scene.requested_labels(&[0]);
        if count == 12 {
            assert_eq!(placed.len(), 1);
            assert!(placed[0].1.bounds.min[0] > scene.items()[0].bounds.max[0]);
        } else {
            assert_eq!(placed.len(), 0);
        }
    }
}

#[test]
fn focus_reports_visible_counts_that_have_no_line_anchor() {
    use gosanja_viewer_map_scene::{CompoundView, Selection};
    let scene = CompoundScene::layout(CompoundInput {
        items: vec![item(1, None, false), item(2, None, false)],
        directions: (0..129).map(|id| direction(id, 1, 2)).collect(),
        ..CompoundInput::default()
    })
    .unwrap();
    let mut view = CompoundView::default();
    assert_eq!(view.focus(&scene).unplaced_labels, Vec::<u32>::new());
    assert!(view.select(&scene, Some(Selection::Edge(23))));
    assert_eq!(view.focus(&scene).unplaced_labels, [23]);
    view.set_hidden_edges([23]);
    assert_eq!(view.focus(&scene).unplaced_labels, Vec::<u32>::new());
}

#[test]
fn fit_below_the_interaction_floor_does_not_jump_on_zoom_out() {
    use gosanja_viewer_map_scene::CompoundView;
    let scene = CompoundScene::layout(CompoundInput {
        items: vec![item(1, None, false), item(2, None, false)],
        pins: vec![pin(1, [-20_000.0, 0.0]), pin(2, [20_000.0, 0.0])],
        ..CompoundInput::default()
    })
    .unwrap();
    let mut view = CompoundView::default();
    assert!(view.fit(&scene, [800.0, 900.0]));
    let scale = view.camera().zoom();
    assert!(scale < 0.16);
    view.zoom_at([400.0, 450.0], 0.8);
    assert!(scale.total_cmp(&view.camera().zoom()).is_eq());
}

#[test]
fn initial_fit_anchors_the_start_and_centers_across_both_flows() {
    let viewport = [320.0, 280.0];
    for (flow, axis) in [(LayerDirection::Down, 1), (LayerDirection::Right, 0)] {
        let cross = 1 - axis;
        let mut end = [0.0; 2];
        end[axis] = 1_000.0;
        let scene = CompoundScene::layout(CompoundInput {
            items: vec![item(1, None, false), item(2, None, false)],
            pins: vec![pin(1, [-100.0, -80.0]), pin(2, end)],
            flow,
            ..CompoundInput::default()
        })
        .unwrap();
        let mut view = CompoundView::default();
        assert!(view.fit_initial(&scene, viewport));
        let camera = view.camera();
        assert!(camera.zoom() >= 0.70);
        let [start, end] =
            [scene.bounds().min, scene.bounds().max].map(|point| camera.viewport_point(point));
        assert!((start[axis] - 14.0).abs() < 1e-6);
        assert!((f64::midpoint(start[cross], end[cross]) - viewport[cross] / 2.0).abs() < 1e-6);
        assert!(view.overview(&scene, viewport, [144.0, 96.0]).unwrap().show);
        assert!(view.fit(&scene, viewport));
        assert!(view.camera().zoom() < 0.70);
        assert!(!view.overview(&scene, viewport, [144.0, 96.0]).unwrap().show);
    }
}

#[test]
fn initial_fit_keeps_the_fitted_center_at_the_floor_and_pads_tiny_views() {
    let scene = CompoundScene::layout(CompoundInput {
        items: vec![CompoundItem {
            width: Some(200.0),
            ..item(1, None, false)
        }],
        ..CompoundInput::default()
    })
    .unwrap();
    let mut view = CompoundView::default();
    let viewport = [168.0, 400.0];
    assert!(view.fit(&scene, viewport));
    let fitted = view.camera();
    assert!(fitted.zoom().total_cmp(&0.70).is_eq());
    assert!(view.fit_initial(&scene, viewport));
    assert_eq!(view.camera(), fitted);

    assert!(view.fit_initial(&scene, [52.0, 40.0]));
    let start = view.camera().viewport_point(scene.bounds().min);
    assert!((start[1] - 10.0).abs() < 1e-6);
}

#[test]
fn crowded_compartments_keep_every_direction_and_arrival() {
    let mut input = CompoundInput::default();
    for group in 0..30 {
        let root = group * 10;
        input.items.push(item(root, None, true));
        input
            .items
            .extend((1..10).map(|child| item(root + child, Some(root), false)));
        input.directions.extend(
            (0..9)
                .flat_map(|source| (1..=5).map(move |distance| (source, (source + distance) % 9)))
                .take(40)
                .enumerate()
                .map(|(index, (from, to))| {
                    direction(
                        group * 40 + u32::try_from(index).unwrap(),
                        root + from + 1,
                        root + to + 1,
                    )
                }),
        );
    }
    let scene = CompoundScene::layout(input).unwrap();
    assert_eq!(scene.items().len(), 300);
    assert_eq!(scene.routes().len(), 1_200);
    assert!(scene.routes().iter().all(|route| route.borders.is_empty()));
    assert_eq!(
        scene
            .arrivals()
            .iter()
            .map(|head| head.members.len())
            .sum::<usize>(),
        1_200
    );
}

#[test]
fn historical_geometry_keeps_current_boxes_and_routes_in_both_flows() {
    use gosanja_viewer_map_scene::{HistoricalInput, SceneHit, Selection};

    for flow in [LayerDirection::Down, LayerDirection::Right] {
        let input = CompoundInput {
            items: vec![
                item(1, None, true),
                item(2, Some(1), false),
                item(3, Some(1), false),
            ],
            directions: vec![direction(4, 2, 3)],
            flow,
            ..CompoundInput::default()
        };
        let options = CompoundOptions {
            inline_labels: true,
            ..CompoundOptions::default()
        };
        let current = CompoundScene::layout_with(input.clone(), options.clone()).unwrap();
        assert_eq!(
            current,
            CompoundScene::layout_with_history(
                input.clone(),
                options.clone(),
                HistoricalInput::default()
            )
            .unwrap(),
        );
        let pair = CompoundScene::layout_with_history(
            input,
            options,
            HistoricalInput {
                items: vec![item(6, Some(1), false), item(7, None, false)],
                directions: vec![direction(5, 2, 6), direction(6, 6, 7)],
                labels: [(5, LabelSize::Measured([41.0, 21.0]))].into(),
            },
        )
        .unwrap();
        assert_eq!(&pair.items()[1..3], &current.items()[1..3]);
        assert_eq!(
            pair.routes().iter().find(|route| route.direction.id == 4),
            Some(&current.routes()[0])
        );
        assert_eq!(pair.requested_labels(&[4]), current.requested_labels(&[4]));
        assert_eq!(
            &pair.strokes()[..current.strokes().len()],
            current.strokes()
        );
        assert_eq!(
            &pair.arrivals()[..current.arrivals().len()],
            current.arrivals()
        );
        assert_eq!(pair.items()[0].bounds.min, current.items()[0].bounds.min);
        assert_ne!(pair.items()[0].bounds.max, current.items()[0].bounds.max);
        assert!(pair.items()[0].bounds.contains(pair.items()[3].bounds.max));
        assert!(pair.bounds().contains(pair.items()[4].bounds.max));

        let mut view = CompoundView::default();
        let viewport = [900.0, 840.0];
        assert!(view.fit(&pair, viewport));
        let [x, y] = pair.items()[3].bounds.min;
        let [tx, ty] = view.camera().offset();
        let scale = view.camera().zoom();
        assert_eq!(
            view.pick(&pair, [tx + (x + 10.0) * scale, ty + (y + 10.0) * scale]),
            Some(SceneHit::Item(6))
        );
        assert_eq!(view.selection(), Some(Selection::Card(6)));
        let minimap = view.overview(&pair, viewport, [160.0, 112.0]).unwrap();
        assert!(minimap.viewport.is_some());
        println!(
            "{flow:?}: group {:?} → {:?}; current path {:?}",
            current.items()[0].bounds,
            pair.items()[0].bounds,
            current.routes()[0].points
        );
    }
}

#[test]
fn a_historical_count_cannot_cover_a_current_stroke() {
    use gosanja_viewer_map_scene::{HistoricalInput, LabelAnchor};

    for flow in [LayerDirection::Down, LayerDirection::Right] {
        let scene = CompoundScene::layout_with_history(
            CompoundInput {
                items: vec![item(1, None, false), item(2, None, false)],
                directions: vec![direction(1, 1, 2)],
                flow,
                ..CompoundInput::default()
            },
            CompoundOptions {
                inline_labels: true,
                labels: [(1, LabelSize::Omit)].into(),
                ..CompoundOptions::default()
            },
            HistoricalInput {
                directions: vec![direction(2, 1, 2)],
                ..HistoricalInput::default()
            },
        )
        .unwrap();
        let [current, historical] = scene.routes() else {
            panic!("one current and one historical route");
        };
        assert_eq!(current.points, historical.points);
        let clears_current = |label: LabelAnchor| {
            current.strokes.iter().all(|&index| {
                let stroke = &scene.strokes()[index];
                (0..2).any(|axis| {
                    let start = stroke.from[axis].min(stroke.to[axis]);
                    let end = stroke.from[axis].max(stroke.to[axis]);
                    label.bounds.min[axis] >= end || label.bounds.max[axis] <= start
                })
            })
        };
        let initial = historical.label.expect("room beside the current stroke");
        assert!(clears_current(initial), "{initial:?}");
        let measured = scene
            .requested_labels_with_sizes(&[2], &[(2, LabelSize::Measured([28.0, 21.0]))].into());
        let [(2, measured)] = measured.as_slice() else {
            panic!("expected a measured label for the historical direction: {measured:?}");
        };
        assert!(clears_current(*measured), "{measured:?}");
    }
}

#[test]
fn blocked_container_extension_keeps_its_logical_child_in_a_visible_attached_area() {
    use gosanja_viewer_map_scene::HistoricalInput;

    for flow in [LayerDirection::Down, LayerDirection::Right] {
        let mut input = CompoundInput {
            items: vec![
                item(1, None, true),
                item(2, Some(1), false),
                item(3, Some(1), false),
            ],
            directions: vec![direction(1, 2, 3)],
            flow,
            ..CompoundInput::default()
        };
        let frame = CompoundScene::layout(input.clone()).unwrap().items()[0].bounds;
        input
            .items
            .extend([item(4, None, false), item(5, None, false)]);
        input.pins = vec![
            pin(1, frame.min),
            pin(4, [frame.max[0] + 40.0, frame.min[1]]),
            pin(5, [frame.min[0], frame.max[1] + 40.0]),
        ];
        let current = CompoundScene::layout(input.clone()).unwrap();
        let compare = CompoundScene::layout_with_history(
            input,
            CompoundOptions::default(),
            HistoricalInput {
                items: vec![item(6, Some(1), false)],
                directions: vec![direction(2, 2, 6)],
                ..HistoricalInput::default()
            },
        )
        .unwrap();
        assert_eq!(compare.items().get(..5).unwrap(), current.items());
        assert_eq!(compare.routes()[0], current.routes()[0]);
        let [area] = compare.historical_areas() else {
            panic!("one attached area")
        };
        assert_eq!(area.group, 1);
        assert_eq!(area.items, [6]);
        let removed = &compare.items()[5];
        assert_eq!(removed.item.parent, Some(1));
        assert!(area.bounds.contains(removed.bounds.min));
        assert!(area.bounds.contains(removed.bounds.max));
        assert!(compare.bounds().contains(area.bounds.min));
        assert_eq!(compare.routes()[1].direction.to, 6);
        assert!(
            removed
                .bounds
                .contains(*compare.routes()[1].points.last().unwrap())
        );
    }
}
