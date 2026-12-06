use std::fmt::Write;

use gosanja_schema::snapshot::RefRole;
use gosanja_viewer_model::structure::summary::{
    DefinitionDirection, DefinitionEndpoint, DefinitionExpansion, DefinitionMap,
    DefinitionMapQuery, DefinitionMapView, MapFilter, PolicyTestFiles, ReferenceBasis,
    ReferenceFilter, Scope, SummaryOptions, definition_identity,
};
use gosanja_viewer_model::{Direction, Limits, PageRequest, SnapshotBuilder, SnapshotModel, Table};
use serde_json::json;

const MAIN: &str = "main.rs";
const OTHER: &str = "other.rs";
const POLICY_TEST: &str = "policy-test.rs";

#[test]
fn stable_definition_identity_encodes_the_full_key_digest() {
    assert_eq!(
        definition_identity("컴파일러::definition"),
        "d:v44jQ1nAFcS_dPSW5ep2Pq8LaU_sgb51x8u2JhnQutc"
    );
}

fn snapshot() -> SnapshotModel {
    let file = |name| json!({"path":name,"lines":30,"bytes":100,"sha256":"0".repeat(64)});
    let definition = |key, kind: &str, path, line| {
        json!({"key":key,"kind":format!("rust:{kind}"),"name":key,
            "def":{"file":path,"name":[line,0,line,1]},"src":"scip:fixture"})
    };
    let reference = |from, to, path, lines: &[u32], role, source| {
        let sites: Vec<_> = lines
            .iter()
            .map(|line| json!([path, line, 0, line, 1]))
            .collect();
        json!({"from":from,"to":to,"rel":"ref","sites":sites,"roles":[role],"src":source})
    };
    let read =
        |from, to, path, lines: &[u32]| reference(from, to, path, lines, "read", "core:read");
    let files = vec![file(MAIN), file(OTHER), file(POLICY_TEST)];
    let mut left = definition("left", "field", MAIN, 2);
    left["parent"] = json!("virtual");
    let mut right = definition("right", "field", MAIN, 3);
    right["parent"] = json!("Data");
    let mut test = definition("mixed_test", "function", MAIN, 14);
    test["test"] = json!("attribute");
    let entities = vec![
        definition("Data", "struct", MAIN, 1),
        json!({"key":"virtual","name":"virtual","parent":"Data","virtual":true,"src":"scip:fixture"}),
        left,
        right,
        test,
        definition("reader", "function", MAIN, 4),
        definition("local", "function", MAIN, 5),
        definition("unlocated", "function", MAIN, 6),
        definition("peer", "function", OTHER, 1),
        definition("policy_test", "function", POLICY_TEST, 1),
        json!({"key":"ghost","name":"ghost","src":"scip:fixture",
            "decls":[{"file":OTHER,"name":[2,0,2,1]},{"file":OTHER,"name":[3,0,3,1]}]}),
    ];
    let externals = vec![json!({"key":"package","symbol":"fixture package",
        "package":{"manager":"cargo","name":"fixture","version":"0.1"},"src":"scip:fixture"})];
    let relations = vec![
        read("Data", "Data", MAIN, &[1]),
        read("Data", "left", MAIN, &[2]),
        read("left", "right", MAIN, &[3]),
        read("reader", "left", MAIN, &[8, 9, 14]),
        reference("reader", "left", MAIN, &[8], "write", "core:write"),
        read("reader", "right", MAIN, &[8]),
        reference("reader", "local", MAIN, &[11], "write", "core:write"),
        read("reader", "ghost", MAIN, &[12]),
        read("reader", "package", MAIN, &[13]),
        read("reader", "unlocated", MAIN, &[]),
        read("mixed_test", "reader", MAIN, &[14]),
        read("peer", "reader", OTHER, &[4, 5]),
        read("policy_test", "reader", POLICY_TEST, &[2]),
    ];
    let manifest = json!({
        "format":"gosanja-snapshot","schema":"0.9","tool":{"name":"gosanja","version":"0.1.0"},
        "project":{"name":"definition-map-test"},"scopes":[{"path":".","indexers":[],
            "layers":{"base":"present","syntax":"not-requested","build":"not-requested","calls":"not-requested"},"builds":[]}],
        "counts":{"files":files.len(),"entities":entities.len(),"relations":relations.len(),
            "externals":externals.len(),"targets":0,"syntax":0,"gaps":0,"dropped_local_references":0}
    });
    let mut builder =
        SnapshotBuilder::begin(&serde_json::to_vec(&manifest).unwrap(), Limits::default()).unwrap();
    for (table, rows) in [
        (Table::Files, files),
        (Table::Entities, entities),
        (Table::Externals, externals),
        (Table::Targets, vec![]),
        (Table::Relations, relations),
        (Table::Syntax, vec![]),
        (Table::Gaps, vec![]),
    ] {
        let mut body = String::new();
        for row in rows {
            writeln!(body, "{row}").unwrap();
        }
        builder.read_table(table, body.as_bytes()).unwrap();
    }
    builder.finish().unwrap()
}

#[test]
fn folds_members_but_keeps_their_exact_pairs_and_the_visible_self_edge() {
    let snapshot = snapshot();
    let summary = snapshot.summary(SummaryOptions::default()).unwrap();
    let view = summary
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    let map = view
        .filtered_definition_map(MAIN, DefinitionMapQuery::default())
        .unwrap();
    assert_eq!(map.basis, ReferenceBasis::All);
    assert_eq!(map.definition_count, 7);
    assert_eq!(map.items.len(), 5);
    let data = map
        .items
        .iter()
        .find(|item| item.definition.key == "Data")
        .unwrap();
    assert!(data.collapsed);
    assert_eq!(data.hidden_members, 2);
    assert_eq!(
        map.outline
            .iter()
            .find(|item| item.definition.key == "left")
            .unwrap()
            .parent,
        Some("Data")
    );

    let request = PageRequest::default();
    let folded = map.direction_evidence("reader", "Data", request).unwrap();
    assert_eq!(folded.total, 4);
    let first = folded.items[0];
    assert_eq!(first.to.key(), "left");
    assert_eq!(first.roles, [RefRole::Read, RefRole::Write].into());
    assert_eq!(first.provenance, ["core:read", "core:write"].into());
    assert_eq!(folded.items[3].site, first.site);
    assert_eq!(folded.items[3].to.key(), "right");
    assert_eq!(map.group_evidence("Data", request).unwrap().total, 2);
    assert_eq!(
        map.direction_evidence("Data", "Data", request)
            .unwrap()
            .total,
        1
    );
    assert!(map.direction_evidence("Data", "left", request).is_err());
    assert!(map.direction_evidence("reader", "ghost", request).is_err());

    let expanded = view
        .filtered_definition_map(
            MAIN,
            DefinitionMapQuery {
                expansion: DefinitionExpansion::Collapsed(&[]),
                ..DefinitionMapQuery::default()
            },
        )
        .unwrap();
    assert_eq!(expanded.items.len(), 7);
    assert_eq!(
        expanded
            .direction_evidence("Data", "left", request)
            .unwrap()
            .total,
        1
    );
    assert_eq!(
        expanded
            .direction_evidence("left", "right", request)
            .unwrap()
            .total,
        1
    );
}

fn placed_sites(map: &DefinitionMap<'_>, direction: Direction) -> usize {
    map.neighbors("reader", direction)
        .filter(|reference| {
            let peer = match direction {
                Direction::Incoming => reference.from,
                Direction::Outgoing => reference.to,
            };
            matches!(peer, DefinitionEndpoint::Entity(row) if row.def.is_some())
                && reference.site.is_some()
        })
        .count()
}

#[test]
fn focuses_on_exact_peers_and_applies_minimum_only_to_lines() {
    let snapshot = snapshot();
    let summary = snapshot
        .summary(SummaryOptions {
            test_files: Some(PolicyTestFiles {
                rule: "tests",
                pattern: "policy-test.rs",
                files: &[POLICY_TEST],
            }),
            ..SummaryOptions::default()
        })
        .unwrap();
    let view = summary
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    let query = |minimum_references| DefinitionMapQuery {
        view: DefinitionMapView::Focused { anchor: "reader" },
        filter: MapFilter {
            roles: &[RefRole::Read],
            minimum_references,
        },
        ..DefinitionMapQuery::default()
    };
    let low = view.filtered_definition_map(MAIN, query(1)).unwrap();
    let high = view.filtered_definition_map(MAIN, query(4)).unwrap();
    assert_eq!(low.filter_impact.tests.definitions, 2);
    assert_eq!(low.filter_impact.tests.files, 1);
    assert_eq!(low.filter_impact.tests.dependencies, 2);
    assert_eq!(low.filter_impact.role_dependencies, 1);
    assert_eq!(high.filter_impact.minimum_dependencies, 3);
    assert_eq!(high.directions.len(), 0);
    assert!(low.items.iter().any(|item| item.definition.key == "left"));
    assert!(low.items.iter().any(|item| item.definition.key == "peer"));
    assert!(low.items.iter().all(|item| !item.collapsed));

    for direction in [Direction::Incoming, Direction::Outgoing] {
        let lines: usize = low
            .directions
            .iter()
            .filter(|row| match direction {
                Direction::Incoming => row.to == "reader",
                Direction::Outgoing => row.from == "reader",
            })
            .map(DefinitionDirection::references)
            .sum();
        assert_eq!(
            lines,
            if direction == Direction::Incoming {
                2
            } else {
                3
            }
        );
        assert_eq!(placed_sites(&low, direction), lines);
        assert_eq!(placed_sites(&high, direction), lines);
    }
    let outgoing: Vec<_> = low.neighbors("reader", Direction::Outgoing).collect();
    assert!(
        outgoing
            .iter()
            .any(|row| matches!(row.to, DefinitionEndpoint::External(_)))
    );
    assert!(
        outgoing
            .iter()
            .any(|row| row.to.key() == "ghost" && row.site.is_some())
    );
    assert!(
        outgoing
            .iter()
            .any(|row| row.to.key() == "unlocated" && row.site.is_none())
    );
    let left = low
        .direction_evidence(
            "reader",
            "left",
            PageRequest {
                offset: 0,
                limit: 1,
            },
        )
        .unwrap();
    assert_eq!(left.total, 2);
    assert_eq!(left.next_offset, Some(1));
    assert_eq!(left.items[0].provenance, ["core:read"].into());
    assert!(
        high.direction_evidence("reader", "left", PageRequest::default())
            .is_err()
    );

    let hidden = view
        .filtered_definition_map(POLICY_TEST, DefinitionMapQuery::default())
        .unwrap();
    assert!(hidden.file_hidden);
    assert_eq!(hidden.definition_count, 1);
    assert_eq!(hidden.items.len(), 0);
}
