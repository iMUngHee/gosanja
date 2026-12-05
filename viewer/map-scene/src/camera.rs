use std::collections::BTreeSet;

use crate::{Point, Scene};

const MIN_ZOOM: f64 = 0.16;
const MAX_ZOOM: f64 = 3.4;
const EDGE_HIT_PIXELS: f64 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    offset: Point,
    zoom: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            offset: [0.0, 0.0],
            zoom: 1.0,
        }
    }
}

impl Camera {
    #[must_use]
    pub const fn offset(self) -> Point {
        self.offset
    }

    #[must_use]
    pub const fn zoom(self) -> f64 {
        self.zoom
    }

    #[must_use]
    pub fn viewport_point(self, world: Point) -> Point {
        [
            world[0] * self.zoom + self.offset[0],
            world[1] * self.zoom + self.offset[1],
        ]
    }

    pub(crate) fn world_point(self, viewport: Point) -> Point {
        [
            (viewport[0] - self.offset[0]) / self.zoom,
            (viewport[1] - self.offset[1]) / self.zoom,
        ]
    }

    pub fn pan(&mut self, [x, y]: Point) {
        self.set_offset([self.offset[0] + x, self.offset[1] + y]);
    }

    /// Changes scale while keeping the world point under the anchor fixed.
    pub fn zoom_at(&mut self, anchor: Point, multiplier: f64) {
        self.zoom_with_floor(anchor, multiplier, MIN_ZOOM);
    }

    pub(crate) fn zoom_with_floor(&mut self, anchor: Point, multiplier: f64, floor: f64) {
        if multiplier <= 0.0 || !multiplier.is_finite() {
            return;
        }
        let zoom = (self.zoom * multiplier).clamp(floor, MAX_ZOOM);
        let world = self.world_point(anchor);
        let offset = [anchor[0] - world[0] * zoom, anchor[1] - world[1] * zoom];
        if self.set_offset(offset) {
            self.zoom = zoom;
        }
    }

    pub(crate) fn frame(&mut self, offset: Point, scale: f64) {
        if scale.is_finite() && scale > 0.0 && self.set_offset(offset) {
            self.zoom = scale;
        }
    }

    fn set_offset(&mut self, offset: Point) -> bool {
        if !offset.into_iter().all(f64::is_finite) {
            return false;
        }
        self.offset = offset;
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    Card(u32),
    Edge(u32),
}

#[derive(Debug, Default)]
pub struct MapView {
    pub camera: Camera,
    selection: Option<Selection>,
}

impl MapView {
    #[must_use]
    pub const fn selection(&self) -> Option<Selection> {
        self.selection
    }

    /// Selects an item from the accessible row list. Returns whether the ID exists.
    pub fn select(&mut self, scene: &Scene, selection: Option<Selection>) -> bool {
        let valid = match selection {
            Some(Selection::Card(id)) => scene.card(id).is_some(),
            Some(Selection::Edge(id)) => scene.contains_edge(id),
            None => true,
        };
        if valid {
            self.selection = selection;
        }
        valid
    }

    /// Picks the card under the pointer or the closest edge within the screen-space tolerance.
    /// Shared edge segments break ties by ascending edge ID.
    #[must_use]
    pub fn hit(&self, scene: &Scene, viewport: Point) -> Option<Selection> {
        self.hit_filtered(scene, viewport, &BTreeSet::new()).0
    }

    /// Picks a card or reports every visible direction equally close to the pointer.
    #[must_use]
    pub fn hit_filtered(
        &self,
        scene: &Scene,
        viewport: Point,
        hidden: &BTreeSet<u32>,
    ) -> (Option<Selection>, Vec<u32>) {
        let [x, y] = self.camera.world_point(viewport);
        for card in &scene.cards {
            let [left, top] = card.origin;
            if (left..=left + card.size[0]).contains(&x) && (top..=top + card.size[1]).contains(&y)
            {
                return (Some(Selection::Card(card.node.id)), Vec::new());
            }
        }
        let tolerance = EDGE_HIT_PIXELS / self.camera.zoom();
        let mut best = tolerance * tolerance;
        let mut hits = Vec::new();
        for connection in &scene.connections {
            if hidden.contains(&connection.edge.id) {
                continue;
            }
            let squared = connection
                .points
                .array_windows()
                .map(|&[a, b]| {
                    let dx = x - x.clamp(a[0].min(b[0]), a[0].max(b[0]));
                    let dy = y - y.clamp(a[1].min(b[1]), a[1].max(b[1]));
                    dx * dx + dy * dy
                })
                .fold(f64::INFINITY, f64::min);
            if squared < best {
                best = squared;
                hits.clear();
            }
            if squared.total_cmp(&best).is_eq() {
                hits.push(connection.edge.id);
            }
        }
        (hits.first().copied().map(Selection::Edge), hits)
    }

    pub fn pick(&mut self, scene: &Scene, viewport: Point) -> Option<Selection> {
        self.selection = self.hit(scene, viewport);
        self.selection
    }

    /// Pans to a known card without changing the scale.
    pub fn center_card(&mut self, scene: &Scene, id: u32, viewport_size: Point) -> bool {
        let Some(card) = scene.card(id) else {
            return false;
        };
        self.camera.set_offset([
            viewport_size[0] * 0.5 - (card.origin[0] + card.size[0] * 0.5) * self.camera.zoom(),
            viewport_size[1] * 0.5 - (card.origin[1] + card.size[1] * 0.5) * self.camera.zoom(),
        ])
    }
}
