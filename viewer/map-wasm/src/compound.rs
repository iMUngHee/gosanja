//! Additive browser bindings for nested map geometry.

use std::collections::BTreeMap;

use gosanja_viewer_map_scene::{
    CompoundDirection, CompoundInput, CompoundItem, CompoundOptions, CompoundScene, CompoundView,
    DirectionEmphasis, HistoricalInput, ItemEmphasis, LabelSize, LayerDirection, Pin, Point,
    SceneHit, Selection,
};
use js_sys::{Array, Float64Array, JsString, Uint32Array};
use serde::{Deserialize, Serialize};
use tsify::{Ts, Tsify};
use wasm_bindgen::prelude::*;

use crate::{LayerDirectionInput, MapSelection, MapState};

#[derive(Debug, Deserialize, Tsify)]
pub struct CompoundMapInput {
    revision: u32,
    items: Vec<ItemInput>,
    directions: Vec<DirectionInput>,
    #[serde(default)]
    pins: Vec<PinInput>,
    #[serde(default)]
    flow: LayerDirectionInput,
    #[serde(default)]
    ordered_root: bool,
    #[serde(default)]
    inline_labels: bool,
    #[serde(default)]
    historical: Option<HistoricalMapInput>,
}

#[derive(Debug, Deserialize, Tsify)]
struct HistoricalMapInput {
    items: Vec<ItemInput>,
    directions: Vec<DirectionInput>,
}

#[derive(Debug, Deserialize, Tsify)]
struct ItemInput {
    id: u32,
    #[serde(default)]
    parent: Option<u32>,
    #[serde(default)]
    container: bool,
    #[serde(default)]
    rank: u32,
    #[serde(default)]
    ordinal: u32,
    label: String,
    kind: String,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    width: Option<f64>,
    #[serde(default)]
    files: u32,
    #[serde(default)]
    definitions: u32,
}

#[derive(Debug, Deserialize, Tsify)]
struct DirectionInput {
    id: u32,
    from: u32,
    to: u32,
    count: u32,
    #[serde(default)]
    style_group: u32,
    #[serde(default)]
    label: Option<LabelInput>,
}

#[derive(Debug, Deserialize, Tsify)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum LabelInput {
    Measured { size: [f64; 2] },
    Omit,
}

#[derive(Debug, Deserialize, Tsify)]
struct PinInput {
    id: u32,
    origin: [f64; 2],
}

impl From<ItemInput> for CompoundItem {
    fn from(item: ItemInput) -> Self {
        Self {
            id: item.id,
            parent: item.parent,
            container: item.container,
            rank: item.rank,
            ordinal: item.ordinal,
            label: item.label,
            kind: item.kind,
            language: item.language.unwrap_or_default(),
            width: item.width,
            files: item.files,
            definitions: item.definitions,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_layout_round_trip_keeps_historical_geometry_for_local_interaction() {
        let item = |id| CompoundItem {
            id,
            parent: None,
            container: false,
            rank: 0,
            ordinal: id,
            label: id.to_string(),
            kind: "file".into(),
            language: "rust".into(),
            width: Some(158.125),
            files: 1,
            definitions: 1,
        };
        let direction = |id, from, to| CompoundDirection {
            id,
            from,
            to,
            count: 4,
            style_group: 0,
        };
        let scene = CompoundScene::layout_with_history(
            CompoundInput {
                items: vec![item(1), item(2)],
                directions: vec![direction(0, 1, 2)],
                ..CompoundInput::default()
            },
            CompoundOptions {
                labels: BTreeMap::from([(0, LabelSize::Measured([21.8, 7.2]))]),
                inline_labels: true,
                ..CompoundOptions::default()
            },
            HistoricalInput {
                items: vec![item(3)],
                directions: vec![direction(1, 1, 3)],
                labels: BTreeMap::new(),
            },
        )
        .unwrap();
        let mut direct = CompoundMapScene {
            scene,
            view: CompoundView::default(),
            revision: Some(1),
        };
        let mut received =
            CompoundMapScene::from_layout(&direct.layout_bytes().unwrap(), 2).unwrap();
        assert_eq!(received.revision, Some(2));
        assert_eq!(received.scene, direct.scene);
        for layout in [&mut direct, &mut received] {
            layout.view.fit(&layout.scene, [800.0, 600.0]);
            layout.view.set_hidden_edges([1]);
            assert!(layout.view.select(&layout.scene, Some(Selection::Card(1))));
        }
        assert_eq!(
            direct.view.hit(&direct.scene, [400.0, 300.0]),
            received.view.hit(&received.scene, [400.0, 300.0]),
        );
        assert_eq!(
            direct.scene.nearest_pin(1, [60.0, 90.0]),
            received.scene.nearest_pin(1, [60.0, 90.0]),
        );
    }
}

fn unpack_directions(
    input: Vec<DirectionInput>,
) -> (Vec<CompoundDirection>, BTreeMap<u32, LabelSize>) {
    let mut labels = BTreeMap::new();
    let directions = input
        .into_iter()
        .map(|edge| {
            if let Some(label) = edge.label {
                labels.insert(
                    edge.id,
                    match label {
                        LabelInput::Measured { size } => LabelSize::Measured(size),
                        LabelInput::Omit => LabelSize::Omit,
                    },
                );
            }
            CompoundDirection {
                id: edge.id,
                from: edge.from,
                to: edge.to,
                count: edge.count,
                style_group: edge.style_group,
            }
        })
        .collect();
    (directions, labels)
}

/// Immutable geometry, returned once per revision. Record strides are documented
/// next to the bindings in viewer/docs/map-scene.md.
#[derive(Debug)]
#[wasm_bindgen(getter_with_clone)]
pub struct PackedCompoundScene {
    #[wasm_bindgen(readonly)]
    pub revision: u32,
    #[wasm_bindgen(readonly)]
    pub bounds: Float64Array,
    #[wasm_bindgen(readonly)]
    pub items: Uint32Array,
    #[wasm_bindgen(readonly)]
    pub boxes: Float64Array,
    #[wasm_bindgen(readonly)]
    pub text: Array<JsString>,
    #[wasm_bindgen(readonly)]
    pub directions: Uint32Array,
    #[wasm_bindgen(readonly)]
    pub path: Uint32Array,
    #[wasm_bindgen(readonly)]
    pub strokes: Uint32Array,
    #[wasm_bindgen(readonly)]
    pub curves: Float64Array,
    #[wasm_bindgen(readonly)]
    pub arrivals: Uint32Array,
    #[wasm_bindgen(readonly)]
    pub triangles: Float64Array,
    #[wasm_bindgen(readonly)]
    pub members: Uint32Array,
    #[wasm_bindgen(readonly)]
    pub borders: Uint32Array,
    #[wasm_bindgen(readonly)]
    pub border_points: Float64Array,
    #[wasm_bindgen(readonly)]
    pub labels: Uint32Array,
    #[wasm_bindgen(readonly)]
    pub label_boxes: Float64Array,
}

#[derive(Debug)]
#[wasm_bindgen(getter_with_clone)]
pub struct CompoundFocus {
    #[wasm_bindgen(readonly)]
    pub items: Uint32Array,
    #[wasm_bindgen(readonly)]
    pub directions: Uint32Array,
    /// Visible direction IDs whose counts need an alternate display.
    #[wasm_bindgen(readonly)]
    pub unplaced_labels: Uint32Array,
}

#[derive(Debug)]
#[wasm_bindgen(getter_with_clone)]
pub struct CompoundLabels {
    #[wasm_bindgen(readonly)]
    pub labels: Uint32Array,
    #[wasm_bindgen(readonly)]
    pub label_boxes: Float64Array,
}

#[derive(Debug)]
#[wasm_bindgen(getter_with_clone)]
pub struct CompoundHit {
    #[wasm_bindgen(readonly)]
    pub kind: MapSelection,
    /// The item ID for a card or group hit.
    #[wasm_bindgen(readonly)]
    pub id: u32,
    #[wasm_bindgen(readonly)]
    pub candidates: Uint32Array,
    /// Hidden directions on the same geometry as the visible candidates.
    #[wasm_bindgen(readonly)]
    pub hidden_count: u32,
}

#[derive(Debug)]
#[wasm_bindgen(getter_with_clone)]
pub struct CompoundOverview {
    #[wasm_bindgen(readonly)]
    pub x: f64,
    #[wasm_bindgen(readonly)]
    pub y: f64,
    #[wasm_bindgen(readonly)]
    pub scale: f64,
    #[wasm_bindgen(readonly)]
    pub show: bool,
    /// x, y, width, height in minimap pixels, or empty when set outside the scene.
    #[wasm_bindgen(readonly)]
    pub viewport: Float64Array,
}

#[derive(Debug, Serialize, Tsify)]
pub struct HistoricalAreas {
    areas: Vec<HistoricalArea>,
}

#[derive(Debug, Serialize, Tsify)]
struct HistoricalArea {
    group: u32,
    items: Vec<u32>,
    bounds: [f64; 4],
}

#[derive(Debug)]
#[wasm_bindgen]
pub struct CompoundMapScene {
    scene: CompoundScene,
    view: CompoundView,
    revision: Option<u32>,
}

#[wasm_bindgen]
impl CompoundMapScene {
    /// Historical group annotations share the scene's world coordinates.
    ///
    /// # Errors
    /// Returns an error if the coordinates cannot be passed to JavaScript.
    pub fn historical_areas(&self) -> Result<Ts<HistoricalAreas>, JsError> {
        HistoricalAreas {
            areas: self
                .scene
                .historical_areas()
                .iter()
                .map(|area| {
                    let [width, height] = area.bounds.size();
                    HistoricalArea {
                        group: area.group,
                        items: area.items.clone(),
                        bounds: [area.bounds.min[0], area.bounds.min[1], width, height],
                    }
                })
                .collect(),
        }
        .into_ts()
        .map_err(|error| JsError::new(&error.to_string()))
    }

    /// Builds immutable geometry. Recreate the scene to apply a pin revision.
    ///
    /// # Errors
    ///
    /// Reports malformed input, invalid ancestry or fixed positions, and any
    /// capacity constraint from scene construction.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives the JavaScript value"
    )]
    #[wasm_bindgen(constructor)]
    pub fn new(input: Ts<CompoundMapInput>) -> Result<Self, JsError> {
        let input = input
            .to_rust()
            .map_err(|error| JsError::new(&error.to_string()))?;
        let (directions, labels) = unpack_directions(input.directions);
        let options = CompoundOptions {
            ordered_root: input.ordered_root,
            inline_labels: input.inline_labels,
            labels,
        };
        let pins = input
            .pins
            .into_iter()
            .map(|pin| Pin {
                id: pin.id,
                origin: pin.origin,
            })
            .collect();
        let flow = match input.flow {
            LayerDirectionInput::Down => LayerDirection::Down,
            LayerDirectionInput::Right => LayerDirection::Right,
        };
        let current = CompoundInput {
            items: input.items.into_iter().map(CompoundItem::from).collect(),
            directions,
            pins,
            flow,
        };
        let scene = if let Some(historical) = input.historical {
            let (directions, labels) = unpack_directions(historical.directions);
            CompoundScene::layout_with_history(
                current,
                options,
                HistoricalInput {
                    items: historical
                        .items
                        .into_iter()
                        .map(CompoundItem::from)
                        .collect(),
                    directions,
                    labels,
                },
            )
        } else {
            CompoundScene::layout_with(current, options)
        }
        .map_err(|error| JsError::new(&error.to_string()))?;
        Ok(Self {
            scene,
            view: CompoundView::default(),
            revision: Some(input.revision),
        })
    }

    /// Encodes the layout for transfer between this bundle's map instances.
    ///
    /// # Errors
    /// Reports an encoding failure.
    pub fn layout_bytes(&self) -> Result<Vec<u8>, JsError> {
        serde_json::to_vec(&self.scene).map_err(|error| JsError::new(&error.to_string()))
    }

    /// Restores a layout produced by this bundle with a new local viewport.
    ///
    /// # Errors
    /// Reports a decoding failure.
    pub fn from_layout(bytes: &[u8], revision: u32) -> Result<CompoundMapScene, JsError> {
        let scene =
            serde_json::from_slice(bytes).map_err(|error| JsError::new(&error.to_string()))?;
        Ok(Self {
            scene,
            view: CompoundView::default(),
            revision: Some(revision),
        })
    }

    /// Takes a copy of the scene's packed arrays once for painting.
    ///
    /// # Errors
    ///
    /// Reports unrepresentable 32-bit offsets.
    pub fn take_packed(&mut self) -> Result<Option<PackedCompoundScene>, JsError> {
        let Some(revision) = self.revision else {
            return Ok(None);
        };
        let packed = pack(&self.scene, revision)?;
        self.revision = None;
        Ok(Some(packed))
    }

    /// Finds a valid alternate drop against the scene's visible siblings.
    ///
    /// # Errors
    ///
    /// Rejects an unknown item or an invalid requested position.
    pub fn nearest_pin(&self, id: u32, x: f64, y: f64) -> Result<Float64Array, JsError> {
        let pin = self
            .scene
            .nearest_pin(id, [x, y])
            .map_err(|error| JsError::new(&error.to_string()))?;
        Ok(float_pair(pin.origin))
    }

    pub fn fit(&mut self, width: f64, height: f64) -> bool {
        self.view.fit(&self.scene, [width, height])
    }

    pub fn fit_initial(&mut self, width: f64, height: f64) -> bool {
        self.view.fit_initial(&self.scene, [width, height])
    }

    pub fn pan(&mut self, x: f64, y: f64) {
        self.view.pan([x, y]);
    }

    pub fn zoom_at(&mut self, x: f64, y: f64, multiplier: f64) {
        self.view.zoom_at([x, y], multiplier);
    }

    #[must_use]
    pub fn item_anchor(&self, id: u32) -> Option<Float64Array> {
        self.view
            .item_anchor(&self.scene, id)
            .map(|anchor| Float64Array::from(anchor.as_slice()))
    }

    pub fn align_item(&mut self, id: u32, x: f64, y: f64) -> bool {
        self.view.align_item(&self.scene, id, [x, y])
    }

    pub fn reveal_item(&mut self, id: u32, width: f64, height: f64) -> bool {
        self.view.reveal_item(&self.scene, id, [width, height])
    }

    #[must_use]
    pub fn offscreen_items(&self, ids: &Uint32Array, width: f64, height: f64) -> Uint32Array {
        let items: Vec<_> = self
            .view
            .offscreen_items(&self.scene, [width, height], ids.to_vec())
            .into_iter()
            .flat_map(|(side, id)| [side, id])
            .collect();
        Uint32Array::from(items.as_slice())
    }

    pub fn select(&mut self, kind: MapSelection, id: u32) -> bool {
        let selection = match kind {
            MapSelection::None => None,
            MapSelection::Card => Some(Selection::Card(id)),
            MapSelection::Edge => Some(Selection::Edge(id)),
        };
        self.view.select(&self.scene, selection)
    }

    pub fn set_hidden_edges(&mut self, ids: Vec<u32>) {
        self.view.set_hidden_edges(ids);
    }

    #[must_use]
    pub fn hit(&self, x: f64, y: f64) -> CompoundHit {
        hit(self.view.hit(&self.scene, [x, y]))
    }

    pub fn pick(&mut self, x: f64, y: f64) -> CompoundHit {
        hit(self.view.pick(&self.scene, [x, y]))
    }

    #[must_use]
    pub fn view_state(&self) -> MapState {
        let camera = self.view.camera();
        let [x, y] = camera.offset();
        let (selection, id) = match self.view.selection() {
            Some(Selection::Card(id)) => (MapSelection::Card, id),
            Some(Selection::Edge(id)) => (MapSelection::Edge, id),
            None => (MapSelection::None, 0),
        };
        MapState {
            x,
            y,
            zoom: camera.zoom(),
            selection,
            id,
        }
    }

    #[must_use]
    pub fn focus(&self) -> CompoundFocus {
        let focus = self.view.focus(&self.scene);
        let items: Vec<_> = focus
            .items
            .into_iter()
            .map(|item| match item {
                ItemEmphasis::Other => 0,
                ItemEmphasis::Selected => 1,
                ItemEmphasis::Neighbour => 2,
            })
            .collect();
        let directions: Vec<_> = focus
            .directions
            .into_iter()
            .map(|edge| match edge {
                DirectionEmphasis::Other => 0,
                DirectionEmphasis::Incoming => 1,
                DirectionEmphasis::Outgoing => 2,
                DirectionEmphasis::Both => 3,
                DirectionEmphasis::Selected => 4,
                DirectionEmphasis::Hidden => 5,
            })
            .collect();
        CompoundFocus {
            items: Uint32Array::from(items.as_slice()),
            directions: Uint32Array::from(directions.as_slice()),
            unplaced_labels: Uint32Array::from(focus.unplaced_labels.as_slice()),
        }
    }

    #[must_use]
    pub fn requested_labels(&self, ids: &[u32]) -> CompoundLabels {
        Self::label_arrays(self.scene.requested_labels(ids))
    }

    #[must_use]
    pub fn measured_labels(&self, ids: &[u32], sizes: &[f64]) -> CompoundLabels {
        let measurements = ids
            .iter()
            .copied()
            .zip(sizes.as_chunks::<2>().0)
            .filter(|(_, size)| size.iter().all(|&value| value > 0.0 && value <= 65_536.0))
            .map(|(id, size)| (id, LabelSize::Measured(*size)))
            .collect();
        Self::label_arrays(self.scene.requested_labels_with_sizes(ids, &measurements))
    }

    fn label_arrays(anchors: Vec<(u32, gosanja_viewer_map_scene::LabelAnchor)>) -> CompoundLabels {
        let mut labels = Vec::new();
        let mut boxes = Vec::new();
        for (id, anchor) in anchors {
            labels.push(id);
            boxes.extend(anchor.bounds.min);
            boxes.extend(anchor.bounds.size());
            boxes.extend(anchor.attach);
        }
        CompoundLabels {
            labels: Uint32Array::from(labels.as_slice()),
            label_boxes: Float64Array::from(boxes.as_slice()),
        }
    }

    #[must_use]
    pub fn minimap(
        &self,
        width: f64,
        height: f64,
        mini_width: f64,
        mini_height: f64,
    ) -> Option<CompoundOverview> {
        let overview =
            self.view
                .overview(&self.scene, [width, height], [mini_width, mini_height])?;
        let rect = overview
            .viewport
            .map_or_else(Vec::new, |r| [r.min, r.size()].concat());
        Some(CompoundOverview {
            x: overview.offset[0],
            y: overview.offset[1],
            scale: overview.scale,
            show: overview.show,
            viewport: Float64Array::from(rect.as_slice()),
        })
    }
}

fn hit(hit: Option<SceneHit>) -> CompoundHit {
    let (kind, id, candidates, hidden) = match hit {
        Some(SceneHit::Item(id)) => (MapSelection::Card, id, Vec::new(), 0),
        Some(SceneHit::Directions { ids, hidden }) => (MapSelection::Edge, 0, ids, hidden),
        None => (MapSelection::None, 0, Vec::new(), 0),
    };
    CompoundHit {
        kind,
        id,
        candidates: Uint32Array::from(candidates.as_slice()),
        hidden_count: u32::try_from(hidden).expect("limited direction count"),
    }
}

fn float_pair(point: Point) -> Float64Array {
    Float64Array::from(point.as_slice())
}

fn offset(n: usize) -> Result<u32, JsError> {
    u32::try_from(n).map_err(|_| JsError::new("compound scene offset exceeds 32 bits"))
}

struct PackedItems {
    items: Vec<u32>,
    boxes: Vec<f64>,
    text: Array<JsString>,
}

fn pack_items(scene: &CompoundScene) -> Result<PackedItems, JsError> {
    let mut items = Vec::new();
    let mut boxes = Vec::new();
    let text = Array::new_typed();
    for entry in scene.items() {
        let item = &entry.item;
        let parent = if let Some(parent) = item.parent {
            offset(
                scene
                    .items()
                    .binary_search_by_key(&parent, |p| p.item.id)
                    .expect("admitted parent")
                    + 1,
            )?
        } else {
            0
        };
        let flags = u32::from(item.container) | (u32::from(entry.pinned) << 1);
        items.extend([
            item.id,
            parent,
            flags,
            offset(entry.depth)?,
            offset(entry.rank)?,
            offset(entry.ordinal)?,
            item.files,
            item.definitions,
        ]);
        boxes.extend(entry.bounds.min);
        boxes.extend(entry.bounds.size());
        for value in [&item.label, &item.kind, &item.language] {
            text.push(&JsString::from(value.as_str()));
        }
    }
    Ok(PackedItems { items, boxes, text })
}

fn pack(scene: &CompoundScene, revision: u32) -> Result<PackedCompoundScene, JsError> {
    let PackedItems { items, boxes, text } = pack_items(scene)?;
    let mut directions = Vec::new();
    let mut paths = Vec::new();
    let mut borders = Vec::new();
    let mut border_points = Vec::new();
    let mut labels = Vec::new();
    let mut label_boxes = Vec::new();
    for route in scene.routes() {
        let direction = route.direction;
        directions.extend([
            direction.id,
            direction.from,
            direction.to,
            direction.count,
            direction.style_group,
            u32::from(route.feedback),
            offset(paths.len())?,
            offset(route.strokes.len())?,
            offset(route.arrival)?,
        ]);
        for &part in &route.strokes {
            paths.push(offset(part)?);
        }
        for port in &route.borders {
            borders.extend([direction.id, port.container]);
            border_points.extend(port.point);
        }
        if let Some(anchor) = route.label {
            labels.push(direction.id);
            label_boxes.extend(anchor.bounds.min);
            label_boxes.extend(anchor.bounds.size());
            label_boxes.extend(anchor.attach);
        }
    }
    let mut members = Vec::new();
    let mut strokes = Vec::new();
    let mut curves = Vec::new();
    for stroke in scene.strokes() {
        let flags = u32::from(stroke.control.is_some()) | (u32::from(stroke.feedback) << 1);
        strokes.extend([
            offset(members.len())?,
            offset(stroke.members.len())?,
            flags,
            stroke.style_group,
        ]);
        members.extend_from_slice(&stroke.members);
        curves.extend(stroke.from);
        curves.extend(stroke.control.unwrap_or(stroke.from));
        curves.extend(stroke.to);
    }
    let mut arrivals = Vec::new();
    let mut triangles = Vec::new();
    for arrival in scene.arrivals() {
        arrivals.extend([
            offset(members.len())?,
            offset(arrival.members.len())?,
            arrival.target,
            arrival.style_group,
            u32::from(arrival.feedback),
        ]);
        members.extend_from_slice(&arrival.members);
        triangles.extend(arrival.triangle().into_iter().flatten());
    }
    let bounds_rect = scene.bounds();
    let bounds = [bounds_rect.min, bounds_rect.size()].concat();
    Ok(PackedCompoundScene {
        revision,
        bounds: Float64Array::from(bounds.as_slice()),
        items: Uint32Array::from(items.as_slice()),
        boxes: Float64Array::from(boxes.as_slice()),
        text,
        directions: Uint32Array::from(directions.as_slice()),
        path: Uint32Array::from(paths.as_slice()),
        strokes: Uint32Array::from(strokes.as_slice()),
        curves: Float64Array::from(curves.as_slice()),
        arrivals: Uint32Array::from(arrivals.as_slice()),
        triangles: Float64Array::from(triangles.as_slice()),
        members: Uint32Array::from(members.as_slice()),
        borders: Uint32Array::from(borders.as_slice()),
        border_points: Float64Array::from(border_points.as_slice()),
        labels: Uint32Array::from(labels.as_slice()),
        label_boxes: Float64Array::from(label_boxes.as_slice()),
    })
}
