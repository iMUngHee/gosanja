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

#[test]
fn source_attachment_descriptors_match_their_closed_schemas() {
    use gosanja_schema::bundle::{BUNDLE_DESCRIPTOR, SOURCES_DESCRIPTOR, check_sources_descriptor};
    for (bytes, schema) in [
        (
            BUNDLE_DESCRIPTOR,
            include_str!("../../../spec/schema/snapshot-bundle.schema.json"),
        ),
        (
            SOURCES_DESCRIPTOR,
            include_str!("../../../spec/schema/source-set.schema.json"),
        ),
    ] {
        let schema: serde_json::Value = serde_json::from_str(schema).unwrap();
        let mut descriptor: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        let validator = jsonschema::validator_for(&schema).unwrap();
        assert!(validator.is_valid(&descriptor));
        descriptor["schema"] = serde_json::json!("1.1");
        assert!(!validator.is_valid(&descriptor));
    }
    check_sources_descriptor(SOURCES_DESCRIPTOR).unwrap();
    check_sources_descriptor(br#"{"format":"gosanja-snapshot-sources","schema":"1.0","extra":1}"#)
        .unwrap_err();
}
