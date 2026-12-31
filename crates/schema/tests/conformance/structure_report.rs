use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::support::{Schemas, repository};

fn structure_golden(name: &str) -> Value {
    read_structure_golden(&structure_golden_dir().join(name))
}

fn structure_golden_dir() -> PathBuf {
    repository().join("fixtures/structure-report/expected")
}

fn read_structure_golden(path: &Path) -> Value {
    let bytes = fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    serde_json::from_slice(&bytes).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[test]
fn structure_report_goldens_pass_their_schema() {
    let schemas = Schemas::load();
    let mut paths: Vec<_> = fs::read_dir(structure_golden_dir())
        .expect("structure report golden directory")
        .map(|entry| entry.expect("structure report golden entry").path())
        .collect();
    assert!(!paths.is_empty(), "structure report goldens");
    paths.sort_unstable();
    for path in paths {
        schemas.assert_valid("structure-report", &read_structure_golden(&path));
    }
}

#[test]
fn current_check_reports_and_attachment_descriptor_conform() {
    let schemas = Schemas::load();
    let fixture = repository().join("fixtures/snapshot-structure-report/expected");
    for entry in fs::read_dir(fixture).unwrap() {
        let path = entry.unwrap().path();
        let schema = if path.file_name().unwrap() == "structure.json" {
            "structure-attachment"
        } else {
            "structure-report"
        };
        schemas.assert_valid(schema, &read_structure_golden(&path));
    }
    let example =
        repository().join("fixtures/snapshot-structure-report/expected/example-report.json");
    let mut report = read_structure_golden(&example);
    report["rules"][0]
        .as_object_mut()
        .unwrap()
        .remove("test-file-paths");
    schemas.assert_invalid("structure-report", &report);
    let mut report = read_structure_golden(&example);
    report["rules"][0]
        .as_object_mut()
        .unwrap()
        .remove("test-site-pattern");
    schemas.assert_invalid("structure-report", &report);
    let mut report = read_structure_golden(&example);
    report["rules"][0]["directions"]["observed"][0]["count"] = json!(0);
    schemas.assert_invalid("structure-report", &report);
}

#[test]
fn a_violation_needs_its_direction_and_only_a_cycle_has_members() {
    let schemas = Schemas::load();
    let cycle = repository()
        .join("fixtures/snapshot-structure-report/expected")
        .join("check-no-cycles.json");
    let cycle = read_structure_golden(&cycle);
    for report in [
        &cycle,
        &structure_golden("check-violation.json"),
        &structure_golden("check-cycle-regression.json"),
    ] {
        schemas.assert_valid("structure-report", report);
        for field in ["from", "to", "scope", "sites", "kind"] {
            let mut report = report.clone();
            let violation = &mut report["rules"][0]["violations"][0];
            let violation = violation.as_object_mut().expect("a violation");
            violation.remove(field).expect(field);
            schemas.assert_invalid("structure-report", &report);
        }
        let mut other = report.clone();
        let violation = &mut other["rules"][0]["violations"][0];
        if violation["kind"] == "cycle" {
            violation["members"] = json!(["alpha"]);
        } else {
            violation["members"] = json!(["alpha", "beta"]);
        }
        schemas.assert_invalid("structure-report", &other);
    }
}

#[test]
fn scoped_transport_goldens_record_structure_coverage() {
    let schemas = Schemas::load();
    let root = repository().join("fixtures/multi-language/expected-transport");
    for (name, schema) in [
        ("bundle.json", "snapshot-bundle"),
        ("structure.json", "structure-attachment"),
        ("structure-report.json", "structure-report"),
    ] {
        schemas.assert_valid(schema, &read_structure_golden(&root.join(name)));
    }
    let mut report = read_structure_golden(&root.join("structure-report.json"));
    assert_eq!(report["status"], "indeterminate");
    let coverage = &mut report["rules"][0]["coverage"]["notes"][1];
    assert_eq!(coverage["scope-id"], "typescript@nested");
    assert_eq!(coverage["code"], "adapter-index-failed");
    report["format-version"] = json!(2);
    schemas.assert_invalid("structure-report", &report);
}

#[test]
fn structure_reports_allow_extensions_and_optional_evidence() {
    let schemas = Schemas::load();
    let mut explanation = structure_golden("explain-snapshot.json");
    explanation.as_object_mut().unwrap().remove("modules");
    explanation["later-field"] = json!({"origin":"consumer test"});
    explanation["inputs"]["previous"] = explanation["inputs"]["current"].clone();
    explanation["inputs"]["current"]["scopes"][0]["layers"]["syntax"] = json!("later-state");
    let rule = &mut explanation["rules"][0];
    rule["coverage"]["held"] = json!({
        "count":3,"scope":false,"only-production":false,
        "incident":["beta"],"outgoing":["gamma"],"touching":["alpha"],
        "pairs":[{"from":"gamma","to":"alpha","scope":"production"}],
        "except":[{"from":"alpha","to":"beta","scope":"all"}],
        "test-permitted":[{"from":"beta","to":"alpha","scope":"test"}]
    });
    rule["coverage"]["notes"] = json!([
        {"reason":"later-reason","path":".","gap":"later-gap","layer":"later-layer","groups":[]}
    ]);
    rule["coverage"]["gap-rows"] = json!({"later-gap":1});
    schemas.assert_valid("structure-report", &explanation);

    let mut workspace = structure_golden("check-workspace-held.json");
    workspace["rules"][0]["workspace"]["holds"][0]["record"]["line"] = json!(0);
    schemas.assert_invalid("structure-report", &workspace);

    let mut config = structure_golden("explain-config-workspace.json");
    config["rules"][0]["membership"] = json!([]);
    schemas.assert_invalid("structure-report", &config);
}

#[test]
fn structure_report_schema_rejects_unknown_control_values_and_mixed_forms() {
    let schemas = Schemas::load();
    let check = structure_golden("check-pass.json");
    for (field, value) in [
        ("format-version", json!(2)),
        ("status", json!("unrecognized-verdict")),
        ("module", json!("alpha")),
        ("mode", json!("config-only")),
    ] {
        let mut invalid = check.clone();
        invalid[field] = value;
        schemas.assert_invalid("structure-report", &invalid);
    }
    let mut invalid = structure_golden("explain-config-included.json");
    invalid["policy-scope"] = json!("unknown");
    schemas.assert_invalid("structure-report", &invalid);

    let explanation = structure_golden("explain-snapshot.json");
    let mut invalid = explanation.clone();
    invalid["rules"][0]["incoming"][0]["sites"][0]["line"] = json!(0);
    schemas.assert_invalid("structure-report", &invalid);
    let mut invalid = explanation.clone();
    invalid["inputs"]["current"]["snapshot-id"] = json!(null);
    schemas.assert_invalid("structure-report", &invalid);
    let mut invalid = explanation;
    invalid["rules"][0]["incoming"][0]["scope"] = json!("all");
    schemas.assert_invalid("structure-report", &invalid);

    let mut held = structure_golden("check-held.json");
    held["rules"][0]["comparison"]
        .as_object_mut()
        .unwrap()
        .remove("previous");
    schemas.assert_invalid("structure-report", &held);
}
