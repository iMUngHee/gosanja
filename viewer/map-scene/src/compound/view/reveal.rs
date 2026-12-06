use crate::Point;

use super::{CompoundScene, CompoundView, FIT_INSET, Rect, sub};

/// The readable part of a card or of an expanded group's header.
fn readable_box(view: &CompoundView, scene: &CompoundScene, id: u32) -> Option<Rect> {
    let bounds = scene.item(id)?.hit_box();
    let size = bounds.size();
    let camera = view.camera();
    Some(Rect::at(
        camera.viewport_point(bounds.min),
        [size[0].min(220.0) * camera.zoom(), size[1] * camera.zoom()],
    ))
}

impl CompoundView {
    /// Returns the center of the visible label area in CSS pixels.
    #[must_use]
    pub fn item_anchor(&self, scene: &CompoundScene, id: u32) -> Option<Point> {
        let bounds = readable_box(self, scene, id)?;
        Some(std::array::from_fn(|axis| {
            f64::midpoint(bounds.min[axis], bounds.max[axis])
        }))
    }

    /// Moves the label area to a previously recorded viewport position.
    pub fn align_item(&mut self, scene: &CompoundScene, id: u32, position: Point) -> bool {
        let Some(anchor) = self.item_anchor(scene, id) else {
            return false;
        };
        self.pan(sub(position, anchor));
        true
    }

    /// Pans only as far as needed to bring a card's label into view.
    pub fn reveal_item(&mut self, scene: &CompoundScene, id: u32, viewport: Point) -> bool {
        let Some(bounds) = readable_box(self, scene, id) else {
            return false;
        };
        let inset = FIT_INSET.min(viewport[0].min(viewport[1]) / 4.0);
        let delta = std::array::from_fn(|axis| {
            let near = inset - bounds.min[axis];
            let far = viewport[axis] - inset - bounds.max[axis];
            if near > 0.0 || bounds.size()[axis] >= viewport[axis] - 2.0 * inset {
                near
            } else {
                far.min(0.0)
            }
        });
        self.pan(delta);
        true
    }

    /// Returns offscreen item IDs and their dominant clipped edge in left,
    /// right, top, bottom order (indices 0 through 3).
    #[must_use]
    pub fn offscreen_items(
        &self,
        scene: &CompoundScene,
        viewport: Point,
        ids: impl IntoIterator<Item = u32>,
    ) -> Vec<(u32, u32)> {
        ids.into_iter()
            .filter_map(|id| {
                let bounds = readable_box(self, scene, id)?;
                let missing = [
                    -bounds.min[0],
                    bounds.max[0] - viewport[0],
                    -bounds.min[1],
                    bounds.max[1] - viewport[1],
                ];
                let (side, distance) = (0..).zip(missing).max_by(|a, b| a.1.total_cmp(&b.1))?;
                (distance > 0.0).then_some((side, id))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::{CompoundInput, CompoundItem, Pin};

    use super::*;

    #[test]
    fn offscreen_reveal_preserves_zoom_and_allows_a_precise_shared_anchor() {
        let scene = CompoundScene::layout(CompoundInput {
            items: vec![CompoundItem {
                id: 0,
                parent: None,
                container: false,
                rank: 0,
                ordinal: 0,
                label: "definition".into(),
                kind: "function".into(),
                language: "rust".into(),
                width: None,
                files: 0,
                definitions: 0,
            }],
            pins: vec![Pin {
                id: 0,
                origin: [670.0, 110.0],
            }],
            ..CompoundInput::default()
        })
        .unwrap();
        let viewport = [450.0, 300.0];
        let mut view = CompoundView::default();
        view.zoom_at([0.0, 0.0], 0.7);
        let zoom = view.camera().zoom();
        assert_eq!(view.offscreen_items(&scene, viewport, [0]), [(1, 0)]);
        assert!(view.reveal_item(&scene, 0, viewport));
        assert_eq!(view.offscreen_items(&scene, viewport, [0]), []);
        assert!(view.camera().zoom().total_cmp(&zoom).is_eq());
        assert!(view.align_item(&scene, 0, [180.0, 120.0]));
        let [x, y] = view.item_anchor(&scene, 0).unwrap();
        assert!((x - 180.0).abs() < 1e-9 && (y - 120.0).abs() < 1e-9);
    }
}
