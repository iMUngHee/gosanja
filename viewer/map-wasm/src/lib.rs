//! Browser bindings for the pure map scene.

mod compound;

pub use compound::{
    CompoundFocus, CompoundHit, CompoundMapInput, CompoundMapScene, CompoundOverview,
    PackedCompoundScene,
};

use std::collections::{BTreeMap, BTreeSet};

use gosanja_viewer_map_scene::{
    Branch, EdgeInput, LABEL_MINIMUM_ZOOM, LayerDirection, MAX_SCOPE_CARDS, MINIMUM_LANE_PITCH,
    MapView, NodeInput, Scene, Selection, Theme,
};
use js_sys::{Array, Float64Array, JsString, Uint32Array};
use serde::Deserialize;
use tsify::{Ts, Tsify};
use wasm_bindgen::prelude::*;

pub use values::{MapSelection, MapTheme};

mod values {
    #![allow(
        clippy::float_cmp,
        reason = "wasm-bindgen checks numeric enum discriminants in the JavaScript ABI"
    )]

    use wasm_bindgen::prelude::*;

    #[derive(Debug, Clone, Copy)]
    #[wasm_bindgen]
    pub enum MapSelection {
        None,
        Card,
        Edge,
    }

    #[derive(Debug, Clone, Copy)]
    #[wasm_bindgen]
    pub enum MapTheme {
        TokyoNight,
        Catppuccin,
        Dracula,
    }
}

#[derive(Debug, Deserialize, Tsify)]
pub struct MapInput {
    revision: u32,
    nodes: Vec<MapNode>,
    edges: Vec<MapEdge>,
    #[serde(default)]
    readable: bool,
    #[serde(default)]
    bundled: bool,
    /// Selects shared-corridor geometry for readable, bundled maps.
    #[serde(default)]
    top_down: bool,
    #[serde(default)]
    top_down_layout: TopDownLayout,
    #[serde(default)]
    layer_direction: LayerDirectionInput,
    #[serde(default)]
    ring_arcs: Option<bool>,
}

#[derive(Debug, Default, Deserialize, Tsify)]
#[serde(rename_all = "snake_case")]
enum TopDownLayout {
    #[default]
    Ranks,
    Layered,
}

#[derive(Debug, Default, Deserialize, Tsify)]
#[serde(rename_all = "snake_case")]
enum LayerDirectionInput {
    #[default]
    Down,
    Right,
}

#[derive(Debug, Deserialize, Tsify)]
struct MapNode {
    id: u32,
    rank: u32,
    ordinal: u32,
    label: String,
    #[serde(default)]
    width: Option<f64>,
}

#[derive(Debug, Deserialize, Tsify)]
struct MapEdge {
    id: u32,
    source: u32,
    target: u32,
    label: String,
}

/// A snapshot of the immutable geometry. Retain these arrays while painting the revision.
#[derive(Debug)]
#[wasm_bindgen(getter_with_clone)]
pub struct PackedScene {
    #[wasm_bindgen(readonly)]
    pub revision: u32,
    /// Geometry uses the supplied ordering, including when refinement exceeded its budget.
    #[wasm_bindgen(readonly)]
    pub uses_fixed_order: bool,
    /// Geometry intentionally shares the occupied portions of its corridors.
    #[wasm_bindgen(readonly)]
    pub shared_corridors: bool,
    /// Consecutive records of node ID, rank and ordinal in draw order.
    #[wasm_bindgen(readonly)]
    pub nodes: Uint32Array,
    /// Consecutive records of x, y, width and height, in node order.
    #[wasm_bindgen(readonly)]
    pub cards: Float64Array,
    #[wasm_bindgen(readonly)]
    pub node_labels: Array<JsString>,
    /// Consecutive records of edge ID, source ID, target ID, point offset and point count.
    #[wasm_bindgen(readonly)]
    pub edges: Uint32Array,
    /// Consecutive x and y coordinate pairs, indexed by point offset.
    #[wasm_bindgen(readonly)]
    pub points: Float64Array,
    /// Consecutive x and y pairs, one label position per edge.
    #[wasm_bindgen(readonly)]
    pub edge_label_positions: Float64Array,
    #[wasm_bindgen(readonly)]
    pub edge_labels: Array<JsString>,
    /// Consecutive records of edge ID, trunk ID and terminal (0 source, 1 target).
    #[wasm_bindgen(readonly)]
    pub branches: Uint32Array,
}

#[derive(Debug)]
#[wasm_bindgen]
pub struct MapState {
    #[wasm_bindgen(readonly)]
    pub x: f64,
    #[wasm_bindgen(readonly)]
    pub y: f64,
    #[wasm_bindgen(readonly)]
    pub zoom: f64,
    #[wasm_bindgen(readonly)]
    pub selection: MapSelection,
    /// Used only when a card or edge is selected.
    #[wasm_bindgen(readonly)]
    pub id: u32,
}

/// RGBA bytes for background, edge, card, border, text and selection.
#[must_use]
#[wasm_bindgen]
pub fn palette(theme: MapTheme) -> Vec<u8> {
    let theme = match theme {
        MapTheme::TokyoNight => Theme::TokyoNight,
        MapTheme::Catppuccin => Theme::Catppuccin,
        MapTheme::Dracula => Theme::Dracula,
    };
    let colors = theme.palette();
    [
        colors.background,
        colors.edge,
        colors.card,
        colors.border,
        colors.text,
        colors.selection,
    ]
    .concat()
}

#[must_use]
#[wasm_bindgen]
pub fn label_minimum_zoom() -> f64 {
    LABEL_MINIMUM_ZOOM
}

#[must_use]
#[wasm_bindgen]
pub fn minimum_lane_pitch() -> f64 {
    MINIMUM_LANE_PITCH
}

#[must_use]
#[wasm_bindgen]
pub fn max_scope_cards() -> u32 {
    u32::try_from(MAX_SCOPE_CARDS).unwrap_or(u32::MAX)
}

/// # Errors
///
/// Rejects values outside the range of unsigned 32-bit child counts.
#[wasm_bindgen]
pub fn scope_starts_grouped(child_count: f64) -> Result<bool, JsError> {
    if !(0.0..=f64::from(u32::MAX)).contains(&child_count) || child_count.fract() != 0.0 {
        return Err(JsError::new(
            "Child count must be an unsigned 32-bit integer",
        ));
    }
    Ok(child_count > f64::from(max_scope_cards()))
}

#[derive(Debug)]
#[wasm_bindgen]
pub struct MapScene {
    scene: Scene,
    view: MapView,
    branches: Vec<Branch>,
    hidden: BTreeSet<u32>,
    hits: Vec<u32>,
    unpacked_revision: Option<u32>,
    shared_corridors: bool,
}

#[wasm_bindgen]
impl MapScene {
    /// Builds the scene and assigns the supplied revision token to its geometry.
    ///
    /// # Errors
    ///
    /// Rejects malformed input and IDs or ranks that cannot be laid out.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives the JavaScript value"
    )]
    #[wasm_bindgen(constructor)]
    pub fn new(input: Ts<MapInput>) -> Result<Self, JsError> {
        Self::from_input(&input, false)
    }

    /// Routes a scene in the input's original order for measurement.
    ///
    /// # Errors
    ///
    /// Rejects malformed input and IDs or ranks that cannot be laid out.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives the JavaScript value"
    )]
    pub fn fixed_order(input: Ts<MapInput>) -> Result<Self, JsError> {
        Self::from_input(&input, true)
    }

    fn from_input(input: &Ts<MapInput>, fixed: bool) -> Result<Self, JsError> {
        let input = input
            .to_rust()
            .map_err(|error| JsError::new(&error.to_string()))?;
        let shared_corridors = input.top_down && input.readable && input.bundled && !fixed;
        let direction = match input.layer_direction {
            LayerDirectionInput::Down => LayerDirection::Down,
            LayerDirectionInput::Right
                if shared_corridors && matches!(input.top_down_layout, TopDownLayout::Layered) =>
            {
                LayerDirection::Right
            }
            LayerDirectionInput::Right => {
                return Err(JsError::new(
                    "Rightward layer direction requires a layered shared-corridor map",
                ));
            }
        };
        let widths = if input.readable && !fixed {
            input
                .nodes
                .iter()
                .filter_map(|node| node.width.map(|width| (node.id, width)))
                .collect()
        } else {
            BTreeMap::new()
        };
        let nodes = input
            .nodes
            .into_iter()
            .map(|node| NodeInput {
                id: node.id,
                rank: node.rank,
                ordinal: node.ordinal,
                label: node.label,
            })
            .collect();
        let edges = input
            .edges
            .into_iter()
            .map(|edge| EdgeInput {
                id: edge.id,
                source: edge.source,
                target: edge.target,
                label: edge.label,
            })
            .collect();
        let (scene, branches) = if shared_corridors {
            let scene = match input.top_down_layout {
                TopDownLayout::Ranks => Scene::layout_top_down(nodes, edges, &widths),
                TopDownLayout::Layered => {
                    Scene::layout_layered_in(nodes, edges, &widths, direction)
                }
            };
            scene.map(|scene| (scene, Vec::new()))
        } else {
            let scene = if fixed {
                Scene::layout_fixed(nodes, edges)
            } else if input.readable {
                Scene::layout_with_ring_option(
                    nodes,
                    edges,
                    &widths,
                    input.ring_arcs.unwrap_or(true),
                )
            } else {
                Scene::layout(nodes, edges)
            };
            scene.map(|mut scene| {
                let branches = if !input.bundled || fixed {
                    Vec::new()
                } else if input.readable {
                    scene.bundle_readable_directions()
                } else {
                    scene.bundle_directions()
                };
                (scene, branches)
            })
        }
        .map_err(|error| JsError::new(&error.to_string()))?;
        Ok(Self {
            scene,
            view: MapView::default(),
            branches,
            hidden: BTreeSet::new(),
            hits: Vec::new(),
            unpacked_revision: Some(input.revision),
            shared_corridors,
        })
    }

    /// Returns the packed geometry once per scene.
    ///
    /// # Errors
    ///
    /// Returns a JS error if packed point offsets do not fit in 32 bits.
    pub fn take_packed(&mut self) -> Result<Option<PackedScene>, JsError> {
        let Some(revision) = self.unpacked_revision else {
            return Ok(None);
        };
        let mut nodes = Vec::new();
        let mut cards = Vec::new();
        let node_labels = Array::<JsString>::new_typed();
        for card in self.scene.cards() {
            nodes.extend([card.node.id, card.node.rank, card.node.ordinal]);
            cards.extend([card.origin[0], card.origin[1], card.size[0], card.size[1]]);
            node_labels.push(&JsString::from(card.node.label.as_str()));
        }
        let mut edges = Vec::new();
        let mut points = Vec::new();
        let mut edge_label_positions = Vec::new();
        let edge_labels = Array::<JsString>::new_typed();
        for connection in self.scene.connections() {
            let start = u32::try_from(points.len() / 2)
                .map_err(|_| JsError::new("Map scene point offset exceeds 32 bits"))?;
            let count = u32::try_from(connection.points.len())
                .map_err(|_| JsError::new("Map edge point count exceeds 32 bits"))?;
            edges.extend([
                connection.edge.id,
                connection.edge.source,
                connection.edge.target,
                start,
                count,
            ]);
            points.extend(connection.points.iter().flatten().copied());
            edge_label_positions.extend(connection.label_at);
            edge_labels.push(&JsString::from(connection.edge.label.as_str()));
        }
        let branches: Vec<_> = self
            .branches
            .iter()
            .flat_map(|branch| [branch.edge, branch.trunk, u32::from(branch.at_target)])
            .collect();
        self.unpacked_revision = None;
        Ok(Some(PackedScene {
            revision,
            uses_fixed_order: self.scene.uses_fixed_order(),
            shared_corridors: self.shared_corridors,
            nodes: Uint32Array::from(nodes.as_slice()),
            cards: Float64Array::from(cards.as_slice()),
            node_labels,
            edges: Uint32Array::from(edges.as_slice()),
            points: Float64Array::from(points.as_slice()),
            edge_label_positions: Float64Array::from(edge_label_positions.as_slice()),
            edge_labels,
            branches: Uint32Array::from(branches.as_slice()),
        }))
    }

    pub fn pan(&mut self, x: f64, y: f64) {
        self.view.camera.pan([x, y]);
    }

    pub fn zoom_at(&mut self, x: f64, y: f64, multiplier: f64) {
        self.view.camera.zoom_at([x, y], multiplier);
    }

    pub fn select(&mut self, kind: MapSelection, id: u32) -> bool {
        let selection = match kind {
            MapSelection::Card => Some(Selection::Card(id)),
            MapSelection::Edge => Some(Selection::Edge(id)),
            MapSelection::None => None,
        };
        self.view.select(&self.scene, selection)
    }

    pub fn pick(&mut self, x: f64, y: f64) {
        let (selection, hits) = self.view.hit_filtered(&self.scene, [x, y], &self.hidden);
        self.view.select(&self.scene, selection);
        self.hits = hits;
    }

    pub fn set_hidden_edges(&mut self, ids: Vec<u32>) {
        self.hidden = ids.into_iter().collect();
    }

    #[must_use]
    pub fn picked_edges(&self) -> Uint32Array {
        Uint32Array::from(self.hits.as_slice())
    }

    pub fn center_card(&mut self, id: u32, width: f64, height: f64) -> bool {
        self.view.center_card(&self.scene, id, [width, height])
    }

    #[must_use]
    pub fn state(&self) -> MapState {
        let [x, y] = self.view.camera.offset();
        let (selection, id) = match self.view.selection() {
            Some(Selection::Card(id)) => (MapSelection::Card, id),
            Some(Selection::Edge(id)) => (MapSelection::Edge, id),
            None => (MapSelection::None, 0),
        };
        MapState {
            x,
            y,
            zoom: self.view.camera.zoom(),
            selection,
            id,
        }
    }
}
