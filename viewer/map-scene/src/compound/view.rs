mod reveal;

use std::collections::BTreeSet;

use crate::{Camera, LayerDirection, Point, Selection};

use super::{CompoundScene, Rect, Stroke, add, sub};

const MIN_ZOOM: f64 = 0.16;
const OPENING_ZOOM_FLOOR: f64 = 0.70;
const FIT_INSET: f64 = 14.0;
const HIT_RADIUS: f64 = 6.0;
const FIT_TOLERANCE: f64 = 1.0e-8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemEmphasis {
    Other,
    Selected,
    Neighbour,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectionEmphasis {
    Other,
    Incoming,
    Outgoing,
    Both,
    Selected,
    Hidden,
}

/// State entries in the scene's item and direction order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Focus {
    pub items: Vec<ItemEmphasis>,
    pub directions: Vec<DirectionEmphasis>,
    /// Visible counts that need a list entry because they have no line label.
    pub unplaced_labels: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SceneHit {
    Item(u32),
    /// Visible directions and the number of hidden members on the winning geometry.
    Directions {
        ids: Vec<u32>,
        hidden: usize,
    },
}

/// Maps scene coordinates to an aspect-preserving minimap and shows the clipped camera viewport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Overview {
    pub scale: f64,
    pub offset: Point,
    pub viewport: Option<Rect>,
    pub show: bool,
}

/// Camera and selection state for an immutable compound scene.
#[derive(Debug)]
pub struct CompoundView {
    camera: Camera,
    minimum: f64,
    selection: Option<Selection>,
    hidden: BTreeSet<u32>,
}

impl Default for CompoundView {
    fn default() -> Self {
        Self {
            camera: Camera::default(),
            minimum: MIN_ZOOM,
            selection: None,
            hidden: BTreeSet::new(),
        }
    }
}

impl CompoundView {
    #[must_use]
    pub const fn camera(&self) -> Camera {
        self.camera
    }

    #[must_use]
    pub const fn selection(&self) -> Option<Selection> {
        self.selection
    }

    pub fn pan(&mut self, delta: Point) {
        self.camera.pan(delta);
    }

    pub fn zoom_at(&mut self, anchor: Point, multiplier: f64) {
        self.camera
            .zoom_with_floor(anchor, multiplier, self.minimum);
    }

    /// Fits the complete scene in CSS pixels, without magnifying small scopes.
    /// Returns false for an invalid viewport and leaves the camera unchanged.
    pub fn fit(&mut self, scene: &CompoundScene, viewport: Point) -> bool {
        let Some((offset, scale)) = transform(scene.bounds(), viewport, FIT_INSET, 1.0) else {
            return false;
        };
        self.minimum = MIN_ZOOM.min(scale);
        self.camera.frame(offset, scale);
        true
    }

    /// Opens at readable zoom. If the whole scene cannot fit at that scale,
    /// the leading edge stays in view on each overflowing axis. Across the
    /// flow, a fitting scene stays centered.
    pub fn fit_initial(&mut self, scene: &CompoundScene, viewport: Point) -> bool {
        if !self.fit(scene, viewport) {
            return false;
        }
        if self.camera.zoom() < OPENING_ZOOM_FLOOR {
            let bounds = scene.bounds();
            let axis = usize::from(scene.flow == LayerDirection::Down);
            let cross = 1 - axis;
            let inset = FIT_INSET.min(viewport[0].min(viewport[1]) / 4.0);
            let mut offset = [0.0; 2];
            offset[axis] = inset - bounds.min[axis] * OPENING_ZOOM_FLOOR;
            let cross_extent = (bounds.max[cross] - bounds.min[cross]) * OPENING_ZOOM_FLOOR;
            offset[cross] = if cross_extent > viewport[cross] - 2.0 * inset {
                inset - bounds.min[cross] * OPENING_ZOOM_FLOOR
            } else {
                viewport[cross] / 2.0
                    - f64::midpoint(bounds.min[cross], bounds.max[cross]) * OPENING_ZOOM_FLOOR
            };
            self.camera.frame(offset, OPENING_ZOOM_FLOOR);
        }
        true
    }

    pub fn set_hidden_edges(&mut self, ids: impl IntoIterator<Item = u32>) {
        self.hidden = ids.into_iter().collect();
        if matches!(self.selection, Some(Selection::Edge(id)) if self.hidden.contains(&id)) {
            self.selection = None;
        }
    }

    pub fn select(&mut self, scene: &CompoundScene, selection: Option<Selection>) -> bool {
        let valid = match selection {
            Some(Selection::Card(id)) => scene.item(id).is_some(),
            Some(Selection::Edge(id)) => {
                scene
                    .directions()
                    .binary_search_by_key(&id, |e| e.id)
                    .is_ok()
                    && !self.hidden.contains(&id)
            }
            None => true,
        };
        if valid {
            self.selection = selection;
        }
        valid
    }

    #[must_use]
    pub fn focus(&self, scene: &CompoundScene) -> Focus {
        let mut items = vec![ItemEmphasis::Other; scene.items().len()];
        let directions: Vec<_> = scene
            .directions()
            .iter()
            .map(|edge| {
                if self.hidden.contains(&edge.id) {
                    return DirectionEmphasis::Hidden;
                }
                match self.selection {
                    Some(Selection::Edge(id)) if edge.id == id => {
                        neighbour(scene, &mut items, edge.from);
                        neighbour(scene, &mut items, edge.to);
                        DirectionEmphasis::Selected
                    }
                    Some(Selection::Card(id)) if edge.from == id && edge.to == id => {
                        DirectionEmphasis::Both
                    }
                    Some(Selection::Card(id)) => {
                        match (inside(scene, edge.from, id), inside(scene, edge.to, id)) {
                            (true, false) => {
                                neighbour(scene, &mut items, edge.to);
                                DirectionEmphasis::Outgoing
                            }
                            (false, true) => {
                                neighbour(scene, &mut items, edge.from);
                                DirectionEmphasis::Incoming
                            }
                            _ => DirectionEmphasis::Other,
                        }
                    }
                    _ => DirectionEmphasis::Other,
                }
            })
            .collect();
        if let Some(Selection::Card(id)) = self.selection
            && let Ok(index) = scene.items().binary_search_by_key(&id, |item| item.item.id)
        {
            items[index] = ItemEmphasis::Selected;
        }
        let always_show = directions.len() <= 12;
        let unplaced_labels = scene
            .routes()
            .iter()
            .zip(&directions)
            .filter_map(|(route, &emphasis)| {
                (route.label.is_none()
                    && scene.displays_label(route.direction.id)
                    && emphasis != DirectionEmphasis::Hidden
                    && (always_show || emphasis != DirectionEmphasis::Other))
                    .then_some(route.direction.id)
            })
            .collect();
        Focus {
            items,
            directions,
            unplaced_labels,
        }
    }

    /// Picks the deepest item or the visible arrival/stroke membership under a CSS point.
    #[must_use]
    pub fn hit(&self, scene: &CompoundScene, viewport: Point) -> Option<SceneHit> {
        let world = self.camera.world_point(viewport);
        if let Some(item) = scene
            .items()
            .iter()
            .filter(|item| item.hit_box().contains(world))
            .max_by_key(|item| item.depth)
        {
            return Some(SceneHit::Item(item.item.id));
        }
        let head = scene
            .arrivals()
            .iter()
            .filter(|head| triangle_contains(head.triangle(), world))
            .find_map(|head| self.direction_hit(&head.members));
        if head.is_some() {
            return head;
        }

        let limit = HIT_RADIUS / self.camera.zoom();
        let closest = scene
            .strokes()
            .iter()
            .filter(|stroke| stroke.members.iter().any(|id| !self.hidden.contains(id)))
            .filter_map(|stroke| {
                let distance = distance(stroke, world);
                (distance <= limit).then_some((distance, stroke))
            })
            .min_by(|(left, _), (right, _)| left.total_cmp(right));
        if let Some((_, stroke)) = closest {
            return self.direction_hit(&stroke.members);
        }
        scene
            .items()
            .iter()
            .filter(|item| item.item.container && item.bounds.contains(world))
            .max_by_key(|item| item.depth)
            .map(|item| SceneHit::Item(item.item.id))
    }

    /// A shared hit remains a choice. It does not implicitly select an edge.
    pub fn pick(&mut self, scene: &CompoundScene, viewport: Point) -> Option<SceneHit> {
        let hit = self.hit(scene, viewport);
        match &hit {
            Some(SceneHit::Item(id)) => self.selection = Some(Selection::Card(*id)),
            Some(SceneHit::Directions { ids, .. }) if ids.len() == 1 => {
                self.selection = Some(Selection::Edge(ids[0]));
            }
            None => self.selection = None,
            _ => {}
        }
        hit
    }

    /// Supplies the minimap transform and the clipped camera viewport in minimap pixels.
    #[must_use]
    pub fn overview(
        &self,
        scene: &CompoundScene,
        viewport: Point,
        size: Point,
    ) -> Option<Overview> {
        if !valid_size(viewport) {
            return None;
        }
        let bounds = scene.bounds();
        let (offset, scale) = transform(bounds, size, 4.0, f64::MAX)?;
        let min = self.camera.world_point([0.0; 2]);
        let max = self.camera.world_point(viewport);
        let clipped = Rect {
            min: [bounds.min[0].max(min[0]), bounds.min[1].max(min[1])],
            max: [bounds.max[0].min(max[0]), bounds.max[1].min(max[1])],
        };
        let mini = |point: Point| add(offset, point.map(|v| v * scale));
        Some(Overview {
            scale,
            offset,
            viewport: (0..2)
                .all(|i| clipped.min[i] <= clipped.max[i])
                .then(|| Rect {
                    min: mini(clipped.min),
                    max: mini(clipped.max),
                }),
            show: (0..2).any(|i| {
                bounds.min[i] < min[i] - FIT_TOLERANCE || bounds.max[i] > max[i] + FIT_TOLERANCE
            }),
        })
    }

    fn direction_hit(&self, members: &[u32]) -> Option<SceneHit> {
        let ids: Vec<_> = members
            .iter()
            .copied()
            .filter(|id| !self.hidden.contains(id))
            .collect();
        (!ids.is_empty()).then(|| SceneHit::Directions {
            hidden: members.len() - ids.len(),
            ids,
        })
    }
}

fn valid_size(size: Point) -> bool {
    size.into_iter().all(|v| v.is_finite() && v > 0.0)
}

fn transform(bounds: Rect, viewport: Point, inset: f64, ceiling: f64) -> Option<(Point, f64)> {
    if !valid_size(viewport) {
        return None;
    }
    let [width, height] = bounds.size();
    let pad = inset.min(viewport[0].min(viewport[1]) / 4.0);
    let scale = if width > 0.0 || height > 0.0 {
        ceiling
            .min((viewport[0] - 2.0 * pad) / width)
            .min((viewport[1] - 2.0 * pad) / height)
    } else {
        1.0
    };
    let offset = [
        (viewport[0] - width * scale) / 2.0 - bounds.min[0] * scale,
        (viewport[1] - height * scale) / 2.0 - bounds.min[1] * scale,
    ];
    Some((offset, scale))
}

fn neighbour(scene: &CompoundScene, items: &mut [ItemEmphasis], id: u32) {
    if let Ok(index) = scene.items().binary_search_by_key(&id, |item| item.item.id) {
        items[index] = ItemEmphasis::Neighbour;
    }
}

fn inside(scene: &CompoundScene, mut id: u32, ancestor: u32) -> bool {
    loop {
        if id == ancestor {
            return true;
        }
        let Some(parent) = scene.item(id).and_then(|item| item.item.parent) else {
            return false;
        };
        id = parent;
    }
}

fn triangle_contains(vertices: [Point; 3], point: Point) -> bool {
    let cross = |start, end| {
        let [dx, dy] = sub(end, start);
        let [px, py] = sub(point, start);
        dx * py - dy * px
    };
    let [first, second, third] = vertices;
    let areas = [
        cross(first, second),
        cross(second, third),
        cross(third, first),
    ];
    areas.iter().all(|&area| area >= 0.0) || areas.iter().all(|&area| area <= 0.0)
}

fn distance(stroke: &Stroke, point: Point) -> f64 {
    let Some(control) = stroke.control else {
        return segment_distance(stroke.from, stroke.to, point);
    };
    let mut from = stroke.from;
    let mut distance = f64::INFINITY;
    // The scene bounds arcs to radius five. Twelve chords keep the picking
    // approximation subpixel across the complete supported zoom range.
    for step in 1..=12 {
        let t = f64::from(step) / 12.0;
        let s = 1.0 - t;
        let next = [
            s * s * stroke.from[0] + 2.0 * s * t * control[0] + t * t * stroke.to[0],
            s * s * stroke.from[1] + 2.0 * s * t * control[1] + t * t * stroke.to[1],
        ];
        distance = distance.min(segment_distance(from, next, point));
        from = next;
    }
    distance
}

fn segment_distance(start: Point, end: Point, point: Point) -> f64 {
    let delta = sub(end, start);
    let from = sub(point, start);
    let square = delta[0] * delta[0] + delta[1] * delta[1];
    let t = if square > 0.0 {
        ((delta[0] * from[0] + delta[1] * from[1]) / square).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let [x, y] = sub(from, delta.map(|v| v * t));
    x.hypot(y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_fit_aligns_both_leading_edges_when_both_axes_overflow() {
        for flow in [LayerDirection::Down, LayerDirection::Right] {
            let mut scene = CompoundScene {
                items: vec![],
                directions: vec![],
                routes: vec![],
                strokes: vec![],
                arrivals: vec![],
                labels: std::collections::BTreeMap::new(),
                historical_areas: vec![],
                historical_labels: None,
                inline_labels: false,
                flow,
                bounds: Rect::at([-80.0, 40.0], [1000.0, 900.0]),
            };
            let mut view = CompoundView::default();
            let viewport = [400.0, 300.0];
            assert!(view.fit_initial(&scene, viewport));
            assert!((view.camera().zoom() - OPENING_ZOOM_FLOOR).abs() < 1e-12);
            let start = view.camera().viewport_point(scene.bounds().min);
            assert!(
                start.iter().all(|edge| (edge - FIT_INSET).abs() < 1e-12),
                "{flow:?}: {start:?}"
            );
            assert!(view.fit(&scene, viewport));
            assert!(view.camera().zoom() < OPENING_ZOOM_FLOOR);

            let cross = usize::from(flow == LayerDirection::Right);
            scene.bounds.max[cross] = scene.bounds.min[cross] + viewport[cross];
            assert!(view.fit_initial(&scene, viewport));
            let camera = view.camera();
            let [start, end] =
                [scene.bounds().min, scene.bounds().max].map(|point| camera.viewport_point(point));
            let center = f64::midpoint(start[cross], end[cross]);
            assert!((center - viewport[cross] / 2.0).abs() < 1e-12);

            scene.bounds.max[cross] =
                scene.bounds.min[cross] + (viewport[cross] - FIT_INSET) / OPENING_ZOOM_FLOOR;
            assert!(view.fit_initial(&scene, viewport));
            let start = view.camera().viewport_point(scene.bounds().min);
            assert!((start[cross] - FIT_INSET).abs() < 1e-12);
        }
    }

    #[test]
    fn tied_or_hidden_only_strokes_do_not_add_members_to_the_chosen_path() {
        let stroke = |from, to, members| Stroke {
            from,
            to,
            control: None,
            style_group: 0,
            feedback: false,
            members,
        };
        let scene = CompoundScene {
            items: vec![],
            directions: vec![],
            routes: vec![],
            strokes: vec![
                stroke([0.0, 0.0], [20.0, 0.0], vec![1, 2, 3]),
                stroke([10.0, -20.0], [10.0, 20.0], vec![4, 5]),
                stroke([0.0, 0.5], [20.0, 0.5], vec![6]),
            ],
            arrivals: vec![],
            labels: std::collections::BTreeMap::new(),
            historical_areas: vec![],
            historical_labels: None,
            inline_labels: false,
            flow: LayerDirection::Down,
            bounds: Rect::at([0.0, -20.0], [20.0, 40.0]),
        };
        let mut view = CompoundView::default();
        view.set_hidden_edges([3, 5, 6]);
        let shared = Some(SceneHit::Directions {
            ids: vec![1, 2],
            hidden: 1,
        });
        assert_eq!(view.pick(&scene, [10.0, 0.0]), shared);
        assert_eq!(view.selection(), None);
        assert_eq!(view.hit(&scene, [5.0, 0.5]), shared);
        assert_eq!(
            view.pick(&scene, [10.0, 4.0]),
            Some(SceneHit::Directions {
                ids: vec![4],
                hidden: 1,
            })
        );
        assert_eq!(view.selection(), Some(Selection::Edge(4)));
        assert_eq!(view.hit(&scene, [0.0, 12.0]), None);
        view.zoom_at([0.0, 0.0], 2.0);
        assert_eq!(view.hit(&scene, [10.0, 5.0]), shared);
        assert_eq!(view.hit(&scene, [10.0, 7.0]), None);
    }
}
