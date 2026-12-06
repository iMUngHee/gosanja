//! Fixed-rank map geometry and interaction shared by browser and native painters.

mod bundle;
mod camera;
mod compound;
mod flow;
mod layered;
mod layout;
mod order;
mod presentation;
mod routing;
mod spacing;
mod theme;

pub use bundle::Branch;
pub use camera::{Camera, MapView, Selection};
pub use compound::{
    Arrival, BorderPort, CompoundDirection, CompoundError, CompoundInput, CompoundItem,
    CompoundOptions, CompoundScene, CompoundView, DirectionEmphasis, Focus, ItemEmphasis,
    LabelAnchor, LabelSize, Overview, Pin, PlacedItem, Rect, RoutedDirection, SceneHit, Stroke,
};
pub use layered::LayerDirection;
pub use layout::{Card, Connection, EdgeInput, LayoutError, NodeInput, Scene};
pub use theme::{Palette, Theme};

/// World coordinates or viewport coordinates in CSS/logical pixels, as documented by the caller.
pub type Point = [f64; 2];

/// Labels need this much zoom to fit their cards. The row view always exposes them.
pub const LABEL_MINIMUM_ZOOM: f64 = 0.53;

/// Minimum distance between overlapping parallel paths in world units.
/// At the label zoom threshold, this still gives a little over two CSS pixels.
pub const MINIMUM_LANE_PITCH: f64 = 4.0;
/// World-space lane pitch rounded above four CSS pixels at the readable zoom floor.
pub const READABLE_LANE_PITCH: f64 = 8.0;

/// A scope above this size starts grouped in the view. The caller retains all children.
pub const MAX_SCOPE_CARDS: usize = 24;

/// Whether the view should initially present the scope in groups.
#[must_use]
pub const fn scope_requires_groups(children: usize) -> bool {
    children > MAX_SCOPE_CARDS
}
