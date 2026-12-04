//! The Rust types and the JSON Schemas under `spec/schema` must describe the same shapes.
//!
//! Every row a type can serialise has to pass its schema, the snapshots kept in the repository
//! have to pass too, and a few rows the specification forbids have to fail.

#[path = "conformance/adapter.rs"]
mod adapter;
#[path = "conformance/diff.rs"]
mod diff_contract;
#[path = "conformance/snapshot.rs"]
mod snapshot_contract;
#[path = "conformance/structure_report.rs"]
mod structure_report;
#[path = "conformance/support.rs"]
mod support;
