//! Deterministic placement, reference projection, and graph order over supplied snapshot facts.

mod layout;
mod placement;
mod projection;

pub use layout::{LayoutEdge, NodeOrder, order};
pub use placement::{InvalidRule, ModuleRule, Placement};
pub use projection::{Counts, Edge, Projection, Reference, ReferenceSite, SiteBasis, project};
