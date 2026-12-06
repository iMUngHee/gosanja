use crate::Point;

const MIN_ZOOM: f64 = 0.16;
const MAX_ZOOM: f64 = 3.4;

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
