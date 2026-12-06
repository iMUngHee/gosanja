//! Nested map geometry and interaction shared by browser and native painters.

mod camera;
mod compound;
mod layered;
mod theme;

pub use camera::{Camera, Selection};
pub use compound::{
    Arrival, BorderPort, CompoundDirection, CompoundError, CompoundInput, CompoundItem,
    CompoundOptions, CompoundScene, CompoundView, DirectionEmphasis, Focus, HistoricalArea,
    HistoricalInput, ItemEmphasis, LabelAnchor, LabelSize, Overview, Pin, PlacedItem, Rect,
    RoutedDirection, SceneHit, Stroke,
};
pub use layered::LayerDirection;
pub use theme::{Palette, Theme};

/// World coordinates or viewport coordinates in CSS/logical pixels, as documented by the caller.
pub type Point = [f64; 2];

/// Labels need this much zoom to fit their cards. The row view always exposes them.
pub const LABEL_MINIMUM_ZOOM: f64 = 0.53;
