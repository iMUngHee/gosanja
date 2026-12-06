//! Browser bindings for the pure map scene.

mod compound;

pub use compound::{
    CompoundFocus, CompoundHit, CompoundLabels, CompoundMapInput, CompoundMapScene,
    CompoundOverview, PackedCompoundScene,
};

use gosanja_viewer_map_scene::LABEL_MINIMUM_ZOOM;
use serde::Deserialize;
use tsify::Tsify;
use wasm_bindgen::prelude::*;

pub use values::MapSelection;

mod values {
    #![expect(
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
}

#[derive(Debug, Default, Deserialize, Tsify)]
#[serde(rename_all = "snake_case")]
enum LayerDirectionInput {
    #[default]
    Down,
    Right,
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

#[must_use]
#[wasm_bindgen]
pub fn label_minimum_zoom() -> f64 {
    LABEL_MINIMUM_ZOOM
}
