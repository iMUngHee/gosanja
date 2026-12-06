//! Browser bindings for the read-only snapshot model.
#![forbid(unsafe_code)]

mod bundle;
mod compare_map_view;
mod compare_session;
mod compare_tree;
mod compare_view;
mod dto;
mod map_view;
mod query;
mod relation_view;
mod session;
mod source;
mod structure_view;
mod summary_view;

use gosanja_schema::bundle::{
    GRAPH_NAMES, MAX_STRUCTURE_POLICY, MAX_STRUCTURE_REPORT, STRUCTURE_NAMES,
};
use gosanja_viewer_model::bundle::{END_LEN, MAX_BUNDLE, MAX_DESCRIPTOR};
use gosanja_viewer_model::{Limits, Table};
use tsify::{Ts, Tsify};
use wasm_bindgen::prelude::*;

use crate::dto::{Admission, DisplayMessage as M, Problem};

/// Reports the supported snapshot files and the model's default intake limits.
///
/// # Errors
/// Returns a binding error if the values cannot be encoded for JavaScript.
#[wasm_bindgen]
pub fn admission() -> Result<Ts<Admission>, JsValue> {
    let limits = Limits::default();
    let files = std::iter::once("manifest.json")
        .chain(Table::ALL.map(Table::file_name))
        .collect();
    Admission {
        files,
        report_graph_files: GRAPH_NAMES.to_vec(),
        structure_files: STRUCTURE_NAMES.to_vec(),
        structure_policy_bytes: MAX_STRUCTURE_POLICY,
        structure_report_bytes: MAX_STRUCTURE_REPORT,
        snapshot_bytes: limits.snapshot_bytes,
        table_bytes: limits.table_bytes,
        record_bytes: limits.record_bytes,
        records: limits.records,
        source_bytes: limits.source_bytes,
        bundle_bytes: MAX_BUNDLE,
        bundle_end_bytes: END_LEN,
        source_descriptor_bytes: MAX_DESCRIPTOR,
    }
    .into_ts()
    .map_err(|error| {
        Problem::new("binding", M::BindingFailed)
            .with_diagnostic(error.to_string())
            .into()
    })
}
