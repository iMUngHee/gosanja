//! Deterministic placement, reference projection, graph order and cycle splits over supplied
//! snapshot facts.

mod cycles;
mod layout;
mod placement;
mod projection;

pub use cycles::{Split, splits};
pub use layout::{LayoutEdge, NodeOrder, order};
pub use placement::{InvalidRule, ModuleRule, Placement};
pub use projection::{Counts, Edge, Projection, Reference, ReferenceSite, SiteBasis, project};

/// Kinds of definitions that a reference names on the way to another one, which callers leave out
/// when they look for cycles.
///
/// `pub(crate)`, `mod name;` and every name on the path to a Rust item refer to a module. The item
/// has a reference of its own. What is lost is the use of a module that only re-exports the item.
pub const DEFAULT_EXCLUDED_KINDS: &[&str] = &["rust:module"];
