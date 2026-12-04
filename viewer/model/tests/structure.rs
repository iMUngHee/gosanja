use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use gosanja_schema::position::Range;
use gosanja_schema::snapshot::{Layer, LayerState, RefRole};
use gosanja_viewer_model::structure::{
    CallFactsStatus, Endpoint, ModuleRule, NodeId, NodeKind, OwnedStructure, ReferenceKind, Scope,
    SelectionCount, SiteBasis, StructureError, StructureModel, StructureOptions, StructureQuery,
    TestPath, TestView, View,
};
use gosanja_viewer_model::{
    CoverageIssue, CoverageStatus, Direction, Limits, PageRequest, SnapshotBuilder, SnapshotModel,
    Table,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const MAIN: &[u8] = b"zero\none\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n";

#[test]
fn owned_projection_preserves_both_test_views_and_reference_rows() {
    let snapshot = Arc::new(fixture(false, "present"));
    let options = StructureOptions {
        sites: SiteBasis::All,
        ..StructureOptions::default()
    };
    let owned = OwnedStructure::new(Arc::clone(&snapshot), &options).unwrap();
    let graph = owned.model();
    let native = snapshot.structure(&options).unwrap();
    for tests in [TestView::Include, TestView::HideTests] {
        let query = StructureQuery {
            scope: Scope::Root,
            tests,
        };
        let expected = native.view(query).unwrap();
        let cached = graph.view(query).unwrap();
        assert_eq!(expected.totals, cached.totals);
        assert_eq!(expected.coverage, cached.coverage);
        assert_eq!(expected.nodes(), cached.nodes());
        assert_eq!(expected.edges(), cached.edges());
    }
}

fn file(path: &str) -> Value {
    let mut digest = String::new();
    for byte in Sha256::digest(MAIN) {
        write!(digest, "{byte:02x}").unwrap();
    }
    json!({"path":path,"lines":11,"bytes":MAIN.len(),"sha256":digest})
}

fn entity(name: &str, file: &str, line: u32) -> Value {
    json!({
        "key":name,"symbol":name,"name":name,"role":"callable",
        "def":{"file":file,"name":[line,0,line,1]},"src":"scip:fixture"
    })
}

fn relation(from: &str, to: &str, sites: Value) -> Value {
    let mut row = json!({"from":from,"to":to,"rel":"ref","src":"core:reference-in-body"});
    row["sites"] = sites;
    row
}

fn external() -> Value {
    json!({"key":"outside","symbol":"outside","package":{"manager":"fixture","name":"dependency","version":"1"},"src":"scip:fixture"})
}

fn build_snapshot(
    files: Vec<Value>,
    entities: Vec<Value>,
    externals: Vec<Value>,
    relations: Vec<Value>,
    base: &str,
    reversed: bool,
) -> SnapshotModel {
    build_snapshot_with_layers(
        files,
        entities,
        externals,
        relations,
        &json!({"base":base,"syntax":"not-requested","build":"present","calls":"not-requested"}),
        reversed,
    )
}

fn build_snapshot_with_layers(
    mut files: Vec<Value>,
    mut entities: Vec<Value>,
    externals: Vec<Value>,
    mut relations: Vec<Value>,
    layers: &Value,
    reversed: bool,
) -> SnapshotModel {
    if reversed {
        files.reverse();
        entities.reverse();
        relations.reverse();
    }
    let mut loader = SnapshotBuilder::begin(&serde_json::to_vec(&json!({
        "format":"gosanja-snapshot","schema":"0.9","tool":{"name":"gosanja","version":"fixture"},
        "project":{"name":"structure-test"},"scopes":[{"path":".","indexers":[],
            "layers":layers,"builds":[]}],
        "counts":{"files":files.len(),"entities":entities.len(),"externals":externals.len(),"relations":relations.len(),
            "syntax":0,"gaps":0,"targets":0,"dropped_local_references":0}
    })).unwrap(), Limits::default()).unwrap();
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
        loader.read_table(table, body.as_bytes()).unwrap();
    }
    loader.finish().unwrap()
}

fn fixture(reversed: bool, base: &str) -> SnapshotModel {
    let mut probe = file("app/probe.rs");
    probe["test"] = json!("file");
    let files = vec![
        file("app/main.rs"),
        probe,
        file("app/util.rs"),
        file("core/lib.rs"),
        file("api/contracts.rs"),
    ];
    let entities = vec![
        entity("main", "app/main.rs", 0),
        entity("helper", "app/main.rs", 1),
        entity("probe", "app/probe.rs", 0),
        entity("util", "app/util.rs", 0),
        entity("core", "core/lib.rs", 0),
        entity("api", "api/contracts.rs", 0),
        json!({"key":"ghost","name":"ghost","virtual":true,"src":"scip:fixture"}),
    ];
    let relations = vec![
        relation(
            "main",
            "util",
            json!([["app/main.rs", 3, 0, 3, 2], ["app/main.rs", 8, 0, 8, 2]]),
        ),
        relation("util", "main", json!([["app/util.rs", 2, 0, 2, 1]])),
        relation(
            "main",
            "core",
            json!([["app/main.rs", 4, 0, 4, 4], ["app/main.rs", 2, 0, 2, 1]]),
        ),
        relation("helper", "core", json!([["app/main.rs", 4, 0, 4, 4]])),
        relation("probe", "core", json!([["app/probe.rs", 0, 0, 0, 1]])),
        relation("core", "util", json!([["core/lib.rs", 1, 0, 1, 1]])),
        relation("core", "api", json!([["core/lib.rs", 2, 0, 2, 1]])),
        relation("main", "outside", json!([["app/main.rs", 7, 0, 7, 1]])),
        relation("main", "ghost", json!([["app/main.rs", 8, 0, 8, 1]])),
    ];
    build_snapshot(files, entities, vec![external()], relations, base, reversed)
}

fn child(view: &View<'_>, path: &str) -> NodeId {
    view.nodes()
        .iter()
        .find(|node| node.info.path == path)
        .unwrap()
        .info
        .id
}

#[test]
fn edge_pages_merge_target_files_and_skip_source_files_in_recorded_order() {
    let mut test_file = file("app/m.rs");
    test_file["test"] = json!("file");
    let files = vec![
        file("app/a.rs"),
        test_file,
        file("app/z.rs"),
        file("core/a.rs"),
        file("core/b.rs"),
    ];
    let entities = vec![
        entity("source_a", "app/a.rs", 0),
        entity("source_m", "app/m.rs", 0),
        entity("source_z", "app/z.rs", 0),
        entity("target_a", "core/a.rs", 0),
        entity("target_b", "core/b.rs", 0),
    ];
    let relations = vec![
        relation(
            "source_a",
            "target_a",
            json!([["app/a.rs", 3, 0, 3, 1], ["app/a.rs", 5, 0, 5, 1]]),
        ),
        relation(
            "source_a",
            "target_b",
            json!([["app/a.rs", 1, 0, 1, 1], ["app/a.rs", 3, 0, 3, 1]]),
        ),
        relation("source_m", "target_a", json!([["app/m.rs", 0, 0, 0, 1]])),
        relation("source_z", "target_b", json!([["app/z.rs", 0, 0, 0, 1]])),
    ];
    let snapshot = build_snapshot(files, entities, vec![], relations, "present", true);
    let graph = snapshot
        .structure(&StructureOptions {
            sites: SiteBasis::All,
            ..StructureOptions::default()
        })
        .unwrap();
    for (tests, last) in [
        (TestView::Include, "source_m"),
        (TestView::HideTests, "source_z"),
    ] {
        let view = graph
            .view(StructureQuery {
                scope: Scope::Root,
                tests,
            })
            .unwrap();
        let [edge] = view.edges() else {
            panic!("expected one aggregated edge")
        };
        let page = view
            .edge_reference_sites(
                edge.id,
                PageRequest {
                    offset: 2,
                    limit: 3,
                },
            )
            .unwrap();
        assert_eq!(
            page.items
                .iter()
                .map(|item| (item.from, item.to, item.site.site.range().start().0))
                .collect::<Vec<_>>(),
            [
                ("source_a", "target_b", 3),
                ("source_a", "target_a", 5),
                (
                    last,
                    if tests == TestView::Include {
                        "target_a"
                    } else {
                        "target_b"
                    },
                    0
                )
            ],
        );
        let tail = view
            .edge_reference_sites(
                edge.id,
                PageRequest {
                    offset: 5,
                    limit: 1,
                },
            )
            .unwrap();
        assert_eq!(
            tail.items.first().map(|item| item.from),
            (tests == TestView::Include).then_some("source_z")
        );
        assert_eq!(tail.next_offset, None);
        let all = view
            .edge_reference_sites(edge.id, PageRequest::default())
            .unwrap();
        assert_eq!(edge.clone(), *edge);
        assert!(format!("{edge:?}").contains(&format!("sites: {:?}, roles:", all.items)));
    }
}

#[test]
fn edge_equality_distinguishes_sites_with_the_same_counts() {
    let snapshot_with_site_at = |line| {
        build_snapshot(
            vec![file("app.rs"), file("core.rs")],
            vec![
                entity("caller", "app.rs", 0),
                entity("target", "core.rs", 0),
            ],
            vec![],
            vec![relation(
                "caller",
                "target",
                json!([["app.rs", line, 0, line, 1]]),
            )],
            "present",
            true,
        )
    };
    let first = snapshot_with_site_at(1);
    let second = snapshot_with_site_at(2);
    let options = StructureOptions::default();
    let first_graph = first.structure(&options).unwrap();
    let second_graph = second.structure(&options).unwrap();
    let first_view = first_graph.view(StructureQuery::default()).unwrap();
    let second_view = second_graph.view(StructureQuery::default()).unwrap();
    let first_edge = &first_view.edges()[0];
    let second_edge = &second_view.edges()[0];
    assert_eq!(first_edge.references, second_edge.references);
    assert_ne!(first_edge, second_edge);
}

#[test]
fn hidden_sites_do_not_consume_page_offsets_within_or_across_files() {
    let mut test = entity("test", "app/a.rs", 1);
    test["test"] = json!("attribute");
    let snapshot = build_snapshot(
        ["app/a.rs", "app/b.rs", "core/lib.rs"].map(file).to_vec(),
        vec![
            test,
            entity("a", "app/a.rs", 2),
            entity("b", "app/b.rs", 0),
            entity("target", "core/lib.rs", 0),
        ],
        vec![],
        vec![
            relation("test", "target", json!([["app/a.rs", 1, 0, 1, 1]])),
            relation(
                "a",
                "target",
                json!([["app/a.rs", 2, 0, 2, 1], ["app/a.rs", 3, 0, 3, 1]]),
            ),
            relation(
                "b",
                "target",
                json!([["app/b.rs", 0, 0, 0, 1], ["app/b.rs", 1, 0, 1, 1]]),
            ),
        ],
        "present",
        false,
    );
    let graph = snapshot
        .structure(&StructureOptions {
            sites: SiteBasis::All,
            ..StructureOptions::default()
        })
        .unwrap();
    let view = graph
        .view(StructureQuery {
            scope: Scope::Root,
            tests: TestView::HideTests,
        })
        .unwrap();
    let [edge] = view.edges() else {
        panic!("expected one aggregated edge")
    };
    assert_eq!(
        edge.references,
        SelectionCount {
            shown: 4,
            hidden: 1,
        }
    );
    for (offset, file, line, next_offset) in [
        (0, "app/a.rs", 2, Some(1)),
        (1, "app/a.rs", 3, Some(2)),
        (3, "app/b.rs", 1, None),
    ] {
        let page = view
            .edge_reference_sites(edge.id, PageRequest { offset, limit: 1 })
            .unwrap();
        let [item] = page.items.as_slice() else {
            panic!("expected one site at offset {offset}")
        };
        assert_eq!(item.site.site.file(), file);
        assert_eq!(item.site.site.range().start().0, line);
        assert_eq!(page.next_offset, next_offset);
    }
}

#[test]
fn tied_sites_without_target_definitions_sort_by_exact_target() {
    let snapshot = build_snapshot(
        ["app/a.rs", "core/a.rs", "core/z.rs"].map(file).to_vec(),
        vec![
            entity("caller", "app/a.rs", 0),
            json!({"key":"a_target","name":"a_target","src":"scip:fixture",
                "decls":[{"file":"core/z.rs","name":[0,0,0,1]},
                    {"file":"core/z.rs","name":[1,0,1,1]}]}),
            json!({"key":"z_target","name":"z_target","src":"scip:fixture",
                "decls":[{"file":"core/a.rs","name":[0,0,0,1]},
                    {"file":"core/a.rs","name":[1,0,1,1]}]}),
        ],
        vec![],
        vec![
            relation("caller", "a_target", json!([["app/a.rs", 1, 0, 1, 1]])),
            relation("caller", "z_target", json!([["app/a.rs", 1, 0, 1, 1]])),
        ],
        "present",
        false,
    );
    let graph = snapshot
        .structure(&StructureOptions {
            sites: SiteBasis::All,
            ..StructureOptions::default()
        })
        .unwrap();
    let view = graph.view(StructureQuery::default()).unwrap();
    let [edge] = view.edges() else {
        panic!("expected one aggregated edge")
    };
    for (offset, target) in ["a_target", "z_target"].into_iter().enumerate() {
        let page = view
            .edge_reference_sites(edge.id, PageRequest { offset, limit: 1 })
            .unwrap();
        let [item] = page.items.as_slice() else {
            panic!("expected one site at offset {offset}")
        };
        assert_eq!(item.to, target);
        assert_eq!(item.site.target, None);
    }
}

fn recorded_snapshot(name: &str) -> SnapshotModel {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
        .join("expected");
    let manifest = fs::read(directory.join("manifest.json")).unwrap();
    let mut builder = SnapshotBuilder::begin(&manifest, Limits::default()).unwrap();
    for table in Table::ALL {
        let bytes = fs::read(directory.join(table.file_name())).unwrap();
        builder.read_table(table, &bytes).unwrap();
    }
    builder.finish().unwrap()
}

#[test]
fn recorded_relationships_partition_reference_sites_and_count_calls_separately() {
    for (fixture, from, to, references, types, calls, coverage) in [
        (
            "rust-flow",
            "app",
            "kit",
            13,
            2,
            3,
            CallFactsStatus::Partial,
        ),
        (
            "ts-flow",
            "src",
            "packages",
            11,
            1,
            2,
            CallFactsStatus::Partial,
        ),
    ] {
        let snapshot = recorded_snapshot(fixture);
        let graph = snapshot
            .structure(&StructureOptions {
                sites: SiteBasis::All,
                ..StructureOptions::default()
            })
            .unwrap();
        let view = graph.view(StructureQuery::default()).unwrap();
        let edge = view
            .edges()
            .iter()
            .find(|edge| {
                edge.from == Endpoint::Child(child(&view, from))
                    && edge.to == Endpoint::Child(child(&view, to))
            })
            .unwrap();
        let shown = |kind| {
            edge.reference_kinds()
                .iter()
                .find(|entry| entry.kind == kind)
                .unwrap()
                .counts
                .shown
        };
        assert_eq!(edge.references.shown, references);
        assert_eq!(shown(ReferenceKind::Type), types);
        assert_eq!(shown(ReferenceKind::Constant), 0);
        assert_eq!(shown(ReferenceKind::Other), references - types);
        assert_eq!(edge.independent_facts.calls.shown, calls);
        assert_eq!(view.call_facts.status, coverage);
        assert!(view.call_facts.observed_call_rows);
        assert!(view.call_facts.layers.iter().any(|layer| {
            layer.layer == Layer::Calls
                && layer.state
                    == if fixture == "ts-flow" {
                        LayerState::Absent
                    } else {
                        LayerState::Present
                    }
        }));
        if fixture == "rust-flow" {
            assert!(view.call_facts.limitations > 0);
        }
    }
}

#[test]
fn missing_call_layers_keep_the_call_count_unavailable() {
    let snapshot = recorded_snapshot("rust-basic");
    let graph = snapshot.structure(&StructureOptions::default()).unwrap();
    let root = graph.view(StructureQuery::default()).unwrap();
    let view = open(&graph, child(&root, "src"));
    assert_eq!(view.call_facts.status, CallFactsStatus::Absent);
    let edge = view
        .edges()
        .iter()
        .find(|edge| {
            edge.from == Endpoint::Child(child(&view, "src/lib.rs"))
                && edge.to == Endpoint::Child(child(&view, "src/views.rs"))
        })
        .unwrap();
    assert_eq!(edge.independent_facts.calls, SelectionCount::default());
    assert_eq!(edge.reference_kinds().len(), 3);
    assert!(!view.call_facts.observed_call_rows);
}

fn relationship_fixture() -> SnapshotModel {
    let mut test_file = file("app/check.rs");
    test_file["test"] = json!("file");
    let mut constant = entity("constant", "core/lib.rs", 1);
    constant["kind"] = json!("typescript:constant");
    let mut alias = entity("alias", "core/lib.rs", 2);
    alias["kind"] = json!("rust:type-alias");
    let mut tool = external();
    tool["key"] = json!("a-tool");
    tool["symbol"] = json!("a-tool");
    let mut distant = external();
    distant["key"] = json!("z-other");
    distant["symbol"] = json!("z-other");
    let mut test_entity = entity("test_target", "aux/lib.rs", 2);
    test_entity["test"] = json!("attribute");
    let call = |from, to, sites| {
        json!({"from":from,"to":to,"rel":"call","src":"adapter:fixture/calls",
            "mechanism":"static","resolution":"direct","sites":sites,"evidence":[{}]})
    };
    let mut located_call = call("ghost", "target", json!([]));
    located_call["evidence"] = json!([{"file":"core/lib.rs","line":4,"col":0}]);
    build_snapshot_with_layers(
        vec![
            file("app/main.rs"),
            test_file,
            file("core/lib.rs"),
            file("aux/lib.rs"),
        ],
        vec![
            entity("main", "app/main.rs", 0),
            entity("check", "app/check.rs", 0),
            constant,
            alias,
            entity("reader", "core/lib.rs", 3),
            entity("target", "aux/lib.rs", 0),
            test_entity,
            json!({"key":"ghost","name":"ghost","virtual":true,"src":"scip:fixture"}),
        ],
        vec![external(), tool, distant],
        vec![
            relation("main", "constant", json!([["app/main.rs", 1, 0, 1, 1]])),
            relation("check", "constant", json!([["app/check.rs", 1, 0, 1, 1]])),
            relation("check", "alias", json!([["app/check.rs", 2, 0, 2, 1]])),
            relation("test_target", "alias", json!([["aux/lib.rs", 2, 0, 2, 1]])),
            call(
                "main",
                "constant",
                json!([["app/main.rs", 2, 0, 2, 1], ["app/main.rs", 3, 0, 3, 1]]),
            ),
            json!({"from":"main","to":"target","rel":"implements","src":"scip:fixture","sites":[["app/main.rs",0,0,0,1]]}),
            json!({"from":"main","to":"outside","rel":"implements","src":"scip:fixture","sites":[["app/main.rs",0,0,0,1]]}),
            call("main", "outside", json!([])),
            call("check", "a-tool", json!([])),
            call("check", "constant", json!([])),
            located_call,
            call("target", "check", json!([])),
            call("main", "ghost", json!([])),
            call("ghost", "constant", json!([])),
            call("ghost", "outside", json!([])),
            call(
                "ghost",
                "alias",
                json!([["app/main.rs", 4, 0, 4, 1], ["core/lib.rs", 4, 0, 4, 1]]),
            ),
            call("reader", "alias", json!([])),
            call("main", "check", json!([])),
            call("target", "alias", json!([])),
            call("reader", "z-other", json!([])),
        ],
        &json!({"base":"present","syntax":"not-requested","build":"present","calls":"present"}),
        false,
    )
}

#[test]
fn relationship_rows_keep_distinct_direction_and_attribution_counts() {
    let snapshot = relationship_fixture();
    let graph = snapshot
        .structure(&StructureOptions {
            sites: SiteBasis::All,
            ..StructureOptions::default()
        })
        .unwrap();
    let hidden_tests = StructureQuery {
        tests: TestView::HideTests,
        ..StructureQuery::default()
    };
    let view = graph.view(hidden_tests).unwrap();
    let [edge] = view.edges() else {
        panic!("expected one recorded reference direction")
    };
    assert_eq!(
        edge.references,
        SelectionCount {
            shown: 1,
            hidden: 2
        }
    );
    assert_eq!(
        edge.independent_facts.calls,
        SelectionCount {
            shown: 2,
            hidden: 1
        }
    );
    for (kind, shown, hidden, raw) in [
        (ReferenceKind::Constant, 1, 1, &["typescript:constant"][..]),
        (ReferenceKind::Type, 0, 1, &["rust:type-alias"][..]),
        (ReferenceKind::Other, 0, 0, &[][..]),
    ] {
        let entry = edge
            .reference_kinds()
            .iter()
            .find(|row| row.kind == kind)
            .unwrap();
        assert_eq!(entry.counts, SelectionCount { shown, hidden });
        assert_eq!(entry.recorded_kinds, raw);
    }
    assert_eq!(
        view.edge_sites(edge.id, PageRequest::default())
            .unwrap()
            .items
            .len(),
        1
    );
    assert_eq!(view.call_facts.status, CallFactsStatus::Complete);
    let unmapped = view.unmapped_relation_directions;
    assert_eq!(
        unmapped.without_references.directions,
        SelectionCount {
            shown: 2,
            hidden: 1
        }
    );
    assert_eq!(
        unmapped.without_references.facts.calls,
        SelectionCount {
            shown: 1,
            hidden: 1
        }
    );
    assert_eq!(unmapped.without_references.facts.implements.shown, 1);
    assert_eq!(unmapped.reference_edge_hidden.directions.shown, 1);
    assert_eq!(unmapped.reference_edge_hidden.facts.calls.shown, 1);
    assert_eq!(
        view.internal_relation_facts.calls,
        SelectionCount {
            shown: 1,
            hidden: 1
        }
    );
    assert_eq!(view.unplaced_relation_facts.source.calls.shown, 1);
    assert_eq!(view.unplaced_relation_facts.target.calls.shown, 1);
    assert_eq!(view.unplaced_relation_facts.root.calls.shown, 1);
}

#[test]
fn scoped_relationships_exclude_outside_sources_and_keep_attribution() {
    let snapshot = relationship_fixture();
    let graph = snapshot.structure(&StructureOptions::default()).unwrap();
    let root = graph.view(StructureQuery::default()).unwrap();
    let query = StructureQuery {
        scope: Scope::Node(child(&root, "app")),
        tests: TestView::HideTests,
    };
    let app = graph.view(query).unwrap();
    assert_eq!(app.unplaced_relation_facts.source.calls.shown, 1);
    assert_eq!(app.unplaced_relation_facts.target.calls.shown, 0);
    assert_eq!(app.unplaced_relation_facts.root.calls.shown, 0);
    assert_eq!(
        app.unmapped_relation_directions
            .without_references
            .directions,
        SelectionCount {
            shown: 1,
            hidden: 2
        }
    );
    assert_eq!(
        app.unmapped_relation_directions
            .without_references
            .facts
            .calls
            .shown,
        0
    );
    assert_eq!(
        app.unmapped_relation_directions
            .reference_edge_hidden
            .directions
            .hidden,
        1
    );
    let external = graph
        .external_relations(query, PageRequest::default())
        .unwrap();
    assert_eq!(
        external.items.iter().map(|row| row.key).collect::<Vec<_>>(),
        ["outside"]
    );
    assert_eq!(
        external.facts.calls,
        SelectionCount {
            shown: 1,
            hidden: 1
        }
    );
}

#[test]
fn all_recorded_fact_rows_are_accounted_for_in_both_test_views() {
    let snapshot = relationship_fixture();
    let graph = snapshot.structure(&StructureOptions::default()).unwrap();
    for (tests, shown_calls, hidden_calls) in
        [(TestView::Include, 14, 0), (TestView::HideTests, 10, 4)]
    {
        let view = graph
            .view(StructureQuery {
                tests,
                ..StructureQuery::default()
            })
            .unwrap();
        let unmapped = view.unmapped_relation_directions;
        let unplaced = view.unplaced_relation_facts;
        let summaries = [
            view.internal_relation_facts,
            view.external_relation_facts,
            unmapped.without_references.facts,
            unmapped.reference_edge_hidden.facts,
            unplaced.source,
            unplaced.target,
            unplaced.root,
        ];
        let facts = summaries
            .into_iter()
            .chain(view.edges().iter().map(|edge| edge.independent_facts));
        assert_eq!(
            facts.clone().map(|fact| fact.calls.shown).sum::<usize>(),
            shown_calls
        );
        assert_eq!(
            facts.clone().map(|fact| fact.calls.hidden).sum::<usize>(),
            hidden_calls
        );
        assert_eq!(
            facts
                .clone()
                .map(|fact| fact.implements.shown)
                .sum::<usize>(),
            2
        );
        assert_eq!(facts.map(|fact| fact.implements.hidden).sum::<usize>(), 0);
    }
}

#[test]
fn external_relationship_pages_keep_exact_keys_and_hidden_totals() {
    let snapshot = relationship_fixture();
    let graph = snapshot.structure(&StructureOptions::default()).unwrap();
    let hidden_tests = StructureQuery {
        tests: TestView::HideTests,
        ..StructureQuery::default()
    };
    let view = graph.view(hidden_tests).unwrap();
    assert_eq!(
        view.external_relation_facts.calls,
        SelectionCount {
            shown: 2,
            hidden: 1
        }
    );
    assert_eq!(view.external_relation_facts.implements.shown, 1);
    let first = graph
        .external_relations(
            StructureQuery::default(),
            PageRequest {
                offset: 0,
                limit: 1,
            },
        )
        .unwrap();
    let second = graph
        .external_relations(
            StructureQuery::default(),
            PageRequest {
                offset: 1,
                limit: 1,
            },
        )
        .unwrap();
    assert_eq!(first.items[0].key, "outside");
    assert_eq!(first.items[0].package.name, "dependency");
    assert_eq!(first.items[0].facts.implements.shown, 1);
    assert_eq!(first.next_offset, Some(1));
    assert_eq!(second.items[0].key, "a-tool");
    assert_eq!(second.next_offset, Some(2));
    let filtered = graph
        .external_relations(hidden_tests, PageRequest::default())
        .unwrap();
    assert_eq!(filtered.items.len(), 2);
    assert_eq!(filtered.facts, view.external_relation_facts);
}

fn reference_fixture(reversed: bool) -> SnapshotModel {
    let mut probe = file("app/probe.rs");
    probe["test"] = json!("file");
    let files = vec![file("app/main.rs"), probe, file("core/lib.rs")];
    let entities = vec![
        entity("reader", "app/main.rs", 0),
        entity("probe", "app/probe.rs", 0),
        entity("target", "core/lib.rs", 0),
    ];
    let mut access = relation(
        "reader",
        "target",
        json!([["app/main.rs", 2, 0, 2, 1], ["app/main.rs", 4, 0, 4, 1]]),
    );
    access["roles"] = json!(["read", "read", "write"]);
    let mut import = relation("reader", "target", json!([["app/main.rs", 2, 0, 2, 1]]));
    import["roles"] = json!(["import"]);
    import["src"] = json!("adapter:fixture/base");
    let mut test = relation("probe", "target", json!([["app/probe.rs", 1, 0, 1, 1]]));
    test["roles"] = json!(["read"]);
    test["src"] = json!("adapter:fixture/base");
    let unclassified = relation("reader", "target", json!([["app/main.rs", 5, 0, 5, 1]]));
    let mut empty_roles = relation("reader", "target", json!([["app/main.rs", 6, 0, 6, 1]]));
    empty_roles["roles"] = json!([]);
    build_snapshot(
        files,
        entities,
        vec![],
        vec![access, import, test, unclassified, empty_roles],
        "present",
        reversed,
    )
}

#[test]
fn projected_reference_pages_preserve_rows_at_the_same_coordinates() {
    let snapshot = reference_fixture(false);
    let reversed = reference_fixture(true);
    let options = StructureOptions {
        modules: vec![ModuleRule {
            path: "app".into(),
            prefix: true,
            module: "Producers".into(),
            cluster: "Workspace".into(),
        }],
        ..StructureOptions::default()
    };
    let graph = snapshot.structure(&options).unwrap();
    let other = reversed.structure(&options).unwrap();
    let root = graph.view(StructureQuery::default()).unwrap();
    let app = child(&root, "app");
    let grouped = open(&graph, app);
    assert_eq!(
        grouped.edges()[0].from,
        Endpoint::Child(child(&grouped, "Producers"))
    );
    assert_eq!(
        grouped.edges()[0].to,
        Endpoint::Outside(child(&root, "core"))
    );
    for (view, same_view) in [
        (root, other.view(StructureQuery::default()).unwrap()),
        (grouped, open(&other, app)),
    ] {
        let edge = &view.edges()[0];
        let first = PageRequest {
            offset: 0,
            limit: 1,
        };
        let second = PageRequest {
            offset: 1,
            limit: 1,
        };
        let import = view.edge_reference_sites(edge.id, first).unwrap();
        let access = view.edge_reference_sites(edge.id, second).unwrap();
        assert_eq!(
            import,
            same_view.edge_reference_sites(edge.id, first).unwrap()
        );
        assert_eq!(
            access,
            same_view.edge_reference_sites(edge.id, second).unwrap()
        );
        assert_eq!(import.counts, edge.references);
        assert_eq!(import.next_offset, Some(1));
        assert_eq!(access.next_offset, Some(2));
        assert_eq!(import.items[0].site, access.items[0].site);
        assert_eq!(
            import.items[0].site,
            view.edge_sites(edge.id, first).unwrap().items[0]
        );
        assert_eq!(
            (import.items[0].from, import.items[0].to),
            ("reader", "target")
        );
        assert_eq!(
            (access.items[0].from, access.items[0].to),
            ("reader", "target")
        );
        assert_eq!(import.items[0].roles, Some(&[RefRole::Import][..]));
        assert_eq!(
            access.items[0].roles,
            Some(&[RefRole::Read, RefRole::Read, RefRole::Write][..])
        );
        assert_eq!(import.items[0].provenance, "adapter:fixture/base");
        assert_eq!(access.items[0].provenance, "core:reference-in-body");
        let remaining = view
            .edge_reference_sites(
                edge.id,
                PageRequest {
                    offset: 2,
                    limit: 3,
                },
            )
            .unwrap();
        assert_eq!(remaining.items[0].roles, None);
        assert_eq!(remaining.items[1].roles, Some(&[][..]));
        assert_eq!(remaining.items[2].from, "probe");
        assert!(remaining.items[2].site.test);
        assert_eq!(remaining.next_offset, None);
    }
}

#[test]
fn reference_counts_follow_site_basis_and_test_visibility() {
    let snapshot = reference_fixture(false);
    for basis in [SiteBasis::First, SiteBasis::All] {
        let options = StructureOptions {
            sites: basis,
            ..StructureOptions::default()
        };
        let graph = snapshot.structure(&options).unwrap();
        for tests in [TestView::Include, TestView::HideTests] {
            let view = graph
                .view(StructureQuery {
                    tests,
                    ..StructureQuery::default()
                })
                .unwrap();
            let edge = &view.edges()[0];
            let extra = usize::from(basis == SiteBasis::All);
            let hidden = usize::from(tests == TestView::HideTests);
            let count = |shown, hidden| SelectionCount { shown, hidden };
            assert_eq!(edge.references, count(5 + extra - hidden, hidden));
            assert_eq!(
                edge.role_counts()
                    .iter()
                    .map(|entry| (entry.role, entry.references))
                    .collect::<Vec<_>>(),
                [
                    (None, count(2, 0)),
                    (Some(RefRole::Import), count(1, 0)),
                    (Some(RefRole::Write), count(1 + extra, 0)),
                    (Some(RefRole::Read), count(2 + extra - hidden, hidden)),
                ],
            );
            let provenance = edge.provenance_counts();
            assert_eq!(provenance.len(), 2);
            assert_eq!(provenance[0].provenance, "adapter:fixture/base");
            assert_eq!(provenance[0].references, count(2 - hidden, hidden));
            assert_eq!(provenance[1].provenance, "core:reference-in-body");
            assert_eq!(provenance[1].references, count(3 + extra, 0));
            assert_eq!(
                provenance
                    .iter()
                    .map(|entry| entry.references.shown)
                    .sum::<usize>(),
                edge.references.shown
            );
            assert_eq!(
                provenance
                    .iter()
                    .map(|entry| entry.references.hidden)
                    .sum::<usize>(),
                edge.references.hidden
            );
            let page = view
                .edge_reference_sites(edge.id, PageRequest::default())
                .unwrap();
            assert_eq!(page.items.len(), edge.references.shown);
            assert_eq!(
                page.items.iter().filter(|item| item.site.test).count(),
                1 - hidden
            );
        }
    }
}

#[test]
fn scope_graph_preserves_cycles_card_counts_and_both_boundary_directions() {
    let snapshot = fixture(false, "present");
    let graph = snapshot.structure(&StructureOptions::default()).unwrap();
    let root = graph.view(StructureQuery::default()).unwrap();
    assert_eq!(
        root.nodes()
            .iter()
            .map(|node| node.info.path)
            .collect::<Vec<_>>(),
        ["api", "app", "core"]
    );
    assert_eq!(
        root.nodes()[1].order.component,
        root.nodes()[2].order.component
    );
    assert_eq!(root.nodes()[1].order.layer, 0);
    assert_eq!(root.nodes()[0].order.layer, 1);
    assert_eq!(root.totals.files.shown, 5);
    assert_eq!(root.totals.internal.shown, 7);
    assert_eq!(root.coverage.unassigned.shown, 1);
    assert_eq!(root.coverage.external.shown, 1);
    assert_eq!(root.edges().len(), 3);

    let view = graph
        .view(StructureQuery {
            scope: Scope::Node(child(&root, "app")),
            ..StructureQuery::default()
        })
        .unwrap();
    assert_eq!(
        view.nodes()
            .iter()
            .map(|node| node.info.path)
            .collect::<Vec<_>>(),
        ["app/main.rs", "app/probe.rs", "app/util.rs"]
    );
    assert_eq!(
        view.nodes()[0].order.component,
        view.nodes()[2].order.component
    );
    assert_eq!(view.totals.files.shown, 3);
    assert_eq!(view.totals.internal.shown, 2);
    assert_eq!(view.totals.incoming.shown, 1);
    assert_eq!(view.totals.outgoing.shown, 3);
    assert_eq!(view.nodes()[0].totals.incoming.shown, 1);
    assert_eq!(view.nodes()[0].totals.outgoing.shown, 3);
    let incoming = view
        .edges()
        .iter()
        .find(|edge| matches!(edge.from, Endpoint::Outside(_)))
        .unwrap();
    assert_eq!(incoming.to, Endpoint::Child(view.nodes()[2].info.id));
    let page = view
        .edge_sites(incoming.id, PageRequest::default())
        .unwrap();
    assert_eq!(page.items[0].site.file(), "core/lib.rs");
    let outgoing: Vec<_> = view
        .edges()
        .iter()
        .filter(|edge| matches!(edge.to, Endpoint::Outside(_)))
        .collect();
    assert_eq!(
        outgoing
            .iter()
            .map(|edge| edge.references.shown)
            .collect::<Vec<_>>(),
        [2, 1]
    );
}

#[test]
fn evidence_pages_keep_recorded_duplicates_and_match_the_test_filter() {
    let snapshot = fixture(false, "present");
    let graph = snapshot.structure(&StructureOptions::default()).unwrap();
    let root = graph.view(StructureQuery::default()).unwrap();
    assert_eq!(root.coverage.snapshot.status, CoverageStatus::Recorded);
    let app = Endpoint::Child(child(&root, "app"));
    let shown = root.edges().iter().find(|edge| edge.from == app).unwrap();
    assert_eq!(
        shown.references,
        SelectionCount {
            shown: 3,
            hidden: 0
        }
    );

    let filtered = graph
        .view(StructureQuery {
            tests: TestView::HideTests,
            ..StructureQuery::default()
        })
        .unwrap();
    assert_eq!(
        filtered.totals.files,
        SelectionCount {
            shown: 4,
            hidden: 1
        }
    );
    assert_eq!(
        filtered.coverage.snapshot.issues,
        [CoverageIssue::TestEvidenceUnavailable {
            scope: ".",
            layer: Layer::Syntax,
            state: LayerState::NotRequested,
        }]
    );
    let edge = filtered
        .edges()
        .iter()
        .find(|edge| edge.from == app)
        .unwrap();
    assert_eq!(
        edge.references,
        SelectionCount {
            shown: 2,
            hidden: 1
        }
    );
    for offset in 0..2 {
        let page = filtered
            .edge_sites(edge.id, PageRequest { offset, limit: 1 })
            .unwrap();
        assert_eq!(page.counts, edge.references);
        assert_eq!(page.next_offset, (offset == 0).then_some(1));
        assert_eq!(page.items.len(), 1);
        let observation = page.items[0];
        assert_eq!(observation.site.file(), "app/main.rs");
        assert_eq!(observation.site.range(), Range::new(4, 0, 4, 4));
        assert!(!observation.test);
        let source = snapshot.source(observation.site.file(), MAIN).unwrap();
        let positions = source.range(observation.site.range()).unwrap();
        assert_eq!(
            &source.text()[positions.start.offset..positions.end.offset],
            "four"
        );
    }
    assert_eq!(
        filtered
            .edge_sites(
                edge.id,
                PageRequest {
                    offset: 200,
                    limit: 1
                }
            )
            .unwrap()
            .items,
        []
    );
}

#[test]
fn all_sites_and_reordered_input_have_stable_views() {
    let snapshot = fixture(false, "present");
    let reversed = fixture(true, "present");
    let options = StructureOptions {
        sites: SiteBasis::All,
        ..StructureOptions::default()
    };
    let graph = snapshot.structure(&options).unwrap();
    let shuffled = reversed.structure(&options).unwrap();
    let root = graph.view(StructureQuery::default()).unwrap();
    let app = child(&root, "app");
    for scope in [Scope::Root, Scope::Node(app)] {
        let query = StructureQuery {
            scope,
            ..StructureQuery::default()
        };
        let left = graph.view(query).unwrap();
        let right = shuffled.view(query).unwrap();
        assert_eq!(left.nodes(), right.nodes());
        assert_eq!(left.edges(), right.edges());
        assert_eq!(left.totals, right.totals);
        assert_eq!(left.coverage, right.coverage);
    }
    let edge = root
        .edges()
        .iter()
        .find(|edge| edge.from == Endpoint::Child(app))
        .unwrap();
    let page = root.edge_sites(edge.id, PageRequest::default()).unwrap();
    assert_eq!(page.counts.shown, 4);
    assert_eq!(
        page.items
            .iter()
            .map(|site| site.site.range().start().0)
            .collect::<Vec<_>>(),
        [2, 4, 4, 0]
    );
    assert_eq!(
        root.edge_sites(usize::MAX, PageRequest::default())
            .unwrap_err(),
        StructureError::UnknownEdge
    );
    assert_eq!(
        root.edge_sites(
            edge.id,
            PageRequest {
                offset: 0,
                limit: 0
            }
        )
        .unwrap_err(),
        StructureError::InvalidLimit
    );
    assert_eq!(
        graph
            .view(StructureQuery {
                scope: Scope::Node(NodeId(usize::MAX)),
                ..StructureQuery::default()
            })
            .unwrap_err(),
        StructureError::UnknownScope
    );
}

#[test]
fn observed_structure_survives_partial_layer_coverage() {
    let snapshot = fixture(false, "failed");
    let graph = snapshot.structure(&StructureOptions::default()).unwrap();
    let view = graph.view(StructureQuery::default()).unwrap();
    assert_eq!(view.coverage.snapshot.status, CoverageStatus::Partial);
    assert_eq!(view.edges().len(), 3);
}
fn nested_fixture(reversed: bool) -> SnapshotModel {
    const MAIN_FILE: &str = "crates/app/src/main.rs";
    const UTIL: &str = "crates/app/src/util.rs";
    const PROBE: &str = "crates/app/tests/integration.rs";
    const CORE: &str = "crates/core/src/engine.rs";
    const EXTRA: &str = "crates/extra/src/defs.rs";
    const TOOL: &str = "tools/command.rs";

    let files = [MAIN_FILE, UTIL, PROBE, CORE, EXTRA, TOOL]
        .map(file)
        .to_vec();
    let mut helper = entity("engine-helper", CORE, 8);
    helper["name"] = json!("engine");
    let entities = vec![
        entity("main", MAIN_FILE, 0),
        entity("util", UTIL, 0),
        entity("probe", PROBE, 0),
        entity("engine", CORE, 5),
        helper,
        entity("extra", EXTRA, 5),
        entity("tool", TOOL, 0),
        json!({"key":"decl","name":"decl","decls":[{"file":CORE,"name":[6,0,6,1]},{"file":CORE,"name":[7,0,7,1]}],"src":"scip:fixture"}),
        json!({"key":"ghost","name":"ghost","virtual":true,"src":"scip:fixture"}),
    ];
    let at = |file, line| json!([[file, line, 0, line, 1]]);
    let relations = vec![
        relation("main", "util", at(MAIN_FILE, 2)),
        relation("main", "engine", at(MAIN_FILE, 4)),
        relation("main", "engine-helper", at(MAIN_FILE, 4)),
        relation("main", "decl", at(MAIN_FILE, 4)),
        relation("main", "extra", at(MAIN_FILE, 5)),
        relation("engine", "main", at(CORE, 1)),
        relation("tool", "util", at(TOOL, 1)),
        relation("probe", "main", at(PROBE, 1)),
        relation("probe", "outside", at(PROBE, 2)),
        relation("probe", "tool", at(PROBE, 2)),
        relation("probe", "ghost", at(PROBE, 3)),
        relation("util", "ghost", at(UTIL, 3)),
        relation("engine", "ghost", at(CORE, 3)),
        relation("ghost", "main", json!([])),
        relation("ghost", "ghost", json!([])),
    ];
    build_snapshot(
        files,
        entities,
        vec![external()],
        relations,
        "present",
        reversed,
    )
}

#[test]
fn nested_breadcrumbs_and_both_rails_keep_the_nearest_sibling_and_exact_definitions() {
    let snapshot = nested_fixture(false);
    let reordered = nested_fixture(true);
    let options = StructureOptions::default();
    let graph = snapshot.structure(&options).unwrap();
    let replay = reordered.structure(&options).unwrap();
    let root = graph.view(StructureQuery::default()).unwrap();
    let crates = graph
        .view(StructureQuery {
            scope: Scope::Node(child(&root, "crates")),
            ..StructureQuery::default()
        })
        .unwrap();
    assert_eq!(
        crates
            .nodes()
            .iter()
            .map(|node| node.info.name)
            .collect::<Vec<_>>(),
        ["app", "core", "extra"]
    );
    let app = graph
        .view(StructureQuery {
            scope: Scope::Node(child(&crates, "crates/app")),
            ..StructureQuery::default()
        })
        .unwrap();
    let query = StructureQuery {
        scope: Scope::Node(child(&app, "crates/app/src")),
        ..StructureQuery::default()
    };
    let src = graph.view(query).unwrap();
    assert_eq!(src.scope.parent, Some(app.scope.id));
    assert_eq!(
        src.nodes()
            .iter()
            .map(|node| node.info.name)
            .collect::<Vec<_>>(),
        ["main.rs", "util.rs"]
    );
    assert_eq!(src.totals.incoming.shown, 3);
    assert_eq!(src.totals.outgoing.shown, 4);
    let mut incoming = Vec::new();
    let mut outgoing = Vec::new();
    for edge in src.edges() {
        if let Endpoint::Outside(id) = edge.from {
            incoming.push(graph.node(id).unwrap().path);
        }
        if let Endpoint::Outside(id) = edge.to {
            outgoing.push(graph.node(id).unwrap().path);
        }
    }
    incoming.sort_unstable();
    outgoing.sort_unstable();
    assert_eq!(incoming, ["crates/app/tests", "crates/core", "tools"]);
    assert_eq!(outgoing, ["crates/core", "crates/extra"]);

    let core = child(&crates, "crates/core");
    let edge = src
        .edges()
        .iter()
        .find(|edge| edge.to == Endpoint::Outside(core))
        .unwrap();
    let page = src.edge_sites(edge.id, PageRequest::default()).unwrap();
    assert_eq!(page.items.len(), 3);
    assert!(
        page.items
            .iter()
            .all(|item| item.site.range() == Range::new(4, 0, 4, 1))
    );
    let locations: Vec<_> = page
        .items
        .iter()
        .map(|item| {
            item.target
                .map(|target| (target.file, target.range.start().0))
        })
        .collect();
    assert_eq!(
        locations,
        [
            None,
            Some(("crates/core/src/engine.rs", 5)),
            Some(("crates/core/src/engine.rs", 8))
        ]
    );

    let combined = replay.view(query).unwrap();
    assert_eq!(src.nodes(), combined.nodes());
    assert_eq!(src.edges(), combined.edges());
    assert_eq!(src.coverage, combined.coverage);
}

#[test]
fn hide_tests_keeps_global_and_scoped_unplaced_counts_separate() {
    let snapshot = nested_fixture(false);
    let options = StructureOptions {
        test_paths: vec![TestPath::DirectoryComponent("tests".into())],
        ..StructureOptions::default()
    };
    let graph = snapshot.structure(&options).unwrap();
    let root = graph.view(StructureQuery::default()).unwrap();
    let crates = graph
        .view(StructureQuery {
            scope: Scope::Node(child(&root, "crates")),
            ..StructureQuery::default()
        })
        .unwrap();
    let app_id = child(&crates, "crates/app");
    let full = graph
        .view(StructureQuery {
            scope: Scope::Node(app_id),
            ..StructureQuery::default()
        })
        .unwrap();
    assert_eq!(full.nodes().len(), 2);
    assert_eq!(full.coverage.unassigned.shown, 5);
    assert_eq!(full.coverage.scope_unassigned.shown, 3);
    assert_eq!(full.coverage.scope_external.shown, 1);

    let hidden = graph
        .view(StructureQuery {
            scope: Scope::Node(app_id),
            tests: TestView::HideTests,
        })
        .unwrap();
    assert_eq!(hidden.nodes().len(), 1);
    assert_eq!(hidden.nodes()[0].info.name, "src");
    assert_eq!(
        hidden.totals.files,
        SelectionCount {
            shown: 2,
            hidden: 1
        }
    );
    assert_eq!(
        hidden.coverage.unassigned,
        SelectionCount {
            shown: 4,
            hidden: 1
        }
    );
    assert_eq!(
        hidden.coverage.scope_unassigned,
        SelectionCount {
            shown: 2,
            hidden: 1
        }
    );
    assert_eq!(
        hidden.coverage.external,
        SelectionCount {
            shown: 0,
            hidden: 1
        }
    );
    assert_eq!(
        hidden.coverage.scope_external,
        SelectionCount {
            shown: 0,
            hidden: 1
        }
    );

    let src = graph
        .view(StructureQuery {
            scope: Scope::Node(child(&hidden, "crates/app/src")),
            tests: TestView::HideTests,
        })
        .unwrap();
    assert_eq!(
        src.totals.incoming,
        SelectionCount {
            shown: 2,
            hidden: 1
        }
    );
    assert_eq!(
        src.coverage.scope_unassigned,
        SelectionCount {
            shown: 2,
            hidden: 0
        }
    );
    assert_eq!(src.coverage.scope_external, SelectionCount::default());
}

#[test]
fn caller_groups_are_tree_nodes_and_invalid_rules_are_rejected() {
    let snapshot = nested_fixture(false);
    let mut options = StructureOptions {
        modules: vec![ModuleRule {
            path: "crates/app".into(),
            prefix: true,
            module: "Application".into(),
            cluster: "Workspace".into(),
        }],
        ..StructureOptions::default()
    };
    let graph = snapshot.structure(&options).unwrap();
    let root = graph.view(StructureQuery::default()).unwrap();
    let crates = open(&graph, child(&root, "crates"));
    let app = open(&graph, child(&crates, "crates/app"));
    let id = child(&app, "Application");
    let info = graph.node(id).unwrap();
    assert_eq!(info.kind, NodeKind::Group);
    assert_eq!(info.cluster, "Workspace");
    assert_eq!(info.parent, Some(app.scope.id));
    let group = graph
        .view(StructureQuery {
            scope: Scope::Node(id),
            ..StructureQuery::default()
        })
        .unwrap();
    assert_eq!(
        group
            .nodes()
            .iter()
            .map(|node| node.info.path)
            .collect::<Vec<_>>(),
        [
            "crates/app/src/main.rs",
            "crates/app/src/util.rs",
            "crates/app/tests/integration.rs",
        ]
    );
    assert_eq!(
        graph
            .view(StructureQuery {
                scope: Scope::Node(group.nodes()[0].info.id),
                ..StructureQuery::default()
            })
            .unwrap_err(),
        StructureError::UnknownScope
    );
    options.modules[0].path = "../app".into();
    assert_eq!(
        snapshot.structure(&options).unwrap_err(),
        StructureError::InvalidModuleRule
    );
}

#[test]
fn an_empty_snapshot_reports_unavailable_structure() {
    for base in ["present", "failed"] {
        let snapshot = build_snapshot(vec![], vec![], vec![], vec![], base, false);
        let graph = snapshot.structure(&StructureOptions::default()).unwrap();
        let view = graph.view(StructureQuery::default()).unwrap();
        assert_eq!(view.nodes(), []);
        assert_eq!(view.edges(), []);
        assert_eq!(view.totals.files, SelectionCount::default());
        assert_eq!(view.coverage.snapshot.status, CoverageStatus::Unavailable);
    }
}

fn open<'a>(graph: &'a StructureModel<'_>, scope: NodeId) -> View<'a> {
    graph
        .view(StructureQuery {
            scope: Scope::Node(scope),
            ..StructureQuery::default()
        })
        .unwrap()
}

#[test]
fn file_and_prefix_rules_fold_one_group_at_the_common_directory() {
    let files = ["src/foo.rs", "src/foo/part.rs", "src/foobar/other.rs"]
        .map(file)
        .to_vec();
    let entities = vec![
        entity("foo", "src/foo.rs", 0),
        entity("part", "src/foo/part.rs", 0),
        entity("other", "src/foobar/other.rs", 0),
    ];
    let relations = vec![
        relation("foo", "part", json!([["src/foo.rs", 1, 0, 1, 1]])),
        relation("part", "foo", json!([["src/foo/part.rs", 1, 0, 1, 1]])),
    ];
    let snapshot = build_snapshot(files, entities, vec![], relations, "present", false);
    let default = snapshot.structure(&StructureOptions::default()).unwrap();
    let root = default.view(StructureQuery::default()).unwrap();
    let before = open(&default, child(&root, "src"));
    assert_eq!(before.edges().len(), 2);
    let options = StructureOptions {
        modules: [("src/foo.rs", false), ("src/foo", true)]
            .map(|(path, prefix)| ModuleRule {
                path: path.into(),
                prefix,
                module: "foo".into(),
                cluster: "example".into(),
            })
            .to_vec(),
        ..StructureOptions::default()
    };
    let graph = snapshot.structure(&options).unwrap();
    let root = graph.view(StructureQuery::default()).unwrap();
    let after = open(&graph, child(&root, "src"));
    assert_eq!(after.edges(), []);
    assert_eq!(after.totals.internal.shown, before.totals.internal.shown);
    assert_eq!(after.nodes()[0].info.path, "src/foobar");
    let group = open(&graph, child(&after, "foo"));
    assert_eq!(
        group.nodes()[0].order.component,
        group.nodes()[1].order.component
    );
    assert_eq!(group.edges().len(), 2);
    let page = group
        .edge_sites(group.edges()[0].id, PageRequest::default())
        .unwrap();
    assert_eq!(page.items[0].site.file(), "src/foo.rs");
    assert_eq!(page.items[0].target.unwrap().file, "src/foo/part.rs");
}

#[test]
fn groups_span_directory_components_and_keep_same_named_directory() {
    let paths = ["src/foo/one.rs", "src/foobar/two.rs"];
    let files = paths
        .into_iter()
        .chain(["src/foo/ungrouped.rs"])
        .map(file)
        .collect();
    let snapshot = build_snapshot(files, vec![], vec![], vec![], "present", false);
    let graph = snapshot
        .structure(&StructureOptions {
            modules: paths
                .map(|path| ModuleRule {
                    path: path.into(),
                    prefix: false,
                    module: "foo".into(),
                    cluster: "workspace".into(),
                })
                .to_vec(),
            ..StructureOptions::default()
        })
        .unwrap();
    let root = graph.view(StructureQuery::default()).unwrap();
    let src = open(&graph, child(&root, "src"));
    let group = child(&src, "foo");
    let directory = child(&src, "src/foo");
    assert_eq!(graph.node(group).unwrap().kind, NodeKind::Group);
    assert_eq!(graph.node(directory).unwrap().kind, NodeKind::Directory);
    assert_eq!(open(&graph, group).nodes().len(), 2);
    assert_eq!(
        open(&graph, directory).nodes()[0].info.path,
        "src/foo/ungrouped.rs"
    );
}

#[test]
fn definition_neighbors_roll_up_both_member_ends_and_keep_provenance() {
    let from = "app/rank.rs";
    let target = "model/rows.rs";
    let files = [from, target].map(file).to_vec();
    let mut parent = entity("CandidateRow", target, 0);
    parent["role"] = json!("type");
    let mut entities = vec![entity("rank", from, 0), parent];
    let mut relations = vec![relation(
        "rank",
        "CandidateRow",
        json!([[from, 1, 0, 1, 1], [from, 2, 0, 2, 1]]),
    )];
    for i in 1..=10 {
        let key = format!("field-{i:02}");
        let mut member = entity(&key, target, i);
        member["parent"] = json!("CandidateRow");
        member["role"] = json!("member");
        entities.push(member);
        let sites = if i == 1 {
            json!([[from, 3, 0, 3, 1], [from, 4, 0, 4, 1]])
        } else {
            json!([[from, i, 1, i, 2]])
        };
        relations.push(relation("rank", &key, sites));
    }
    relations.push(relation("field-01", "rank", json!([[target, 1, 1, 1, 2]])));
    let snapshot = build_snapshot(files, entities, vec![], relations, "present", false);
    let graph = snapshot.structure(&StructureOptions::default()).unwrap();
    let outgoing = graph
        .definition_neighbors("rank", Direction::Outgoing, TestView::Include)
        .unwrap();
    let neighbors = outgoing.page(PageRequest::default()).unwrap();
    assert_eq!(neighbors.items.len(), 1);
    assert_eq!(neighbors.items[0].key, "CandidateRow");
    assert_eq!(neighbors.items[0].relations.shown, 11);
    assert_eq!(neighbors.items[0].sites.shown, 13);
    let evidence = outgoing
        .evidence("CandidateRow", PageRequest::default())
        .unwrap();
    assert_eq!(
        evidence
            .items
            .iter()
            .filter(|row| row.to == "CandidateRow")
            .count(),
        2
    );
    assert_eq!(
        evidence
            .items
            .iter()
            .filter(|row| row.to.starts_with("field-"))
            .count(),
        11
    );
    let reverse = graph
        .definition_neighbors("CandidateRow", Direction::Outgoing, TestView::Include)
        .unwrap();
    let detail = reverse
        .evidence(
            "rank",
            PageRequest {
                offset: 0,
                limit: 1,
            },
        )
        .unwrap();
    assert_eq!(detail.items[0].from, "field-01");
    assert_eq!(detail.items[0].to, "rank");
    assert_eq!(detail.items[0].provenance, "core:reference-in-body");
    assert_eq!(detail.items[0].site.unwrap().file(), target);
    let incoming = graph
        .definition_neighbors("CandidateRow", Direction::Incoming, TestView::Include)
        .unwrap();
    assert_eq!(
        incoming.page(PageRequest::default()).unwrap().sites.shown,
        13
    );
}

#[test]
fn definition_neighbors_keep_ambiguous_member_targets_separate() {
    let source = "app/rank.rs";
    let target = "model/rows.rs";
    let files = [source, target].map(file).to_vec();
    let entities = vec![
        entity("rank", source, 0),
        entity("row", target, 0),
        json!({"key":"field","symbol":"field","name":"field","role":"member",
            "parent":"row","group":true,"src":"core:identity"}),
        json!({"key":"field-1","symbol":"field","name":"field","role":"member",
            "parent":"row","member_of":"field","src":"scip:fixture",
            "def":{"file":target,"name":[1,0,1,1]}}),
        json!({"key":"field-2","symbol":"field","name":"field","role":"member",
            "parent":"row","member_of":"field","src":"scip:fixture",
            "def":{"file":target,"name":[2,0,2,1]}}),
        json!({"key":"missing","symbol":"missing","name":"missing","role":"member",
            "parent":"row","virtual":true,"src":"scip:fixture"}),
    ];
    let relations = ["field", "field-1", "missing"]
        .into_iter()
        .map(|to| relation("rank", to, json!([[source, 1, 0, 1, 1]])))
        .collect();
    let snapshot = build_snapshot(files, entities, vec![], relations, "present", false);
    let graph = snapshot.structure(&StructureOptions::default()).unwrap();
    let neighborhood = graph
        .definition_neighbors("rank", Direction::Outgoing, TestView::Include)
        .unwrap();
    let page = neighborhood.page(PageRequest::default()).unwrap();
    assert_eq!(
        page.items.iter().map(|row| row.key).collect::<Vec<_>>(),
        ["field", "field-1", "missing"]
    );
    assert_eq!(page.sites.shown, 3);
}

#[test]
fn definition_neighbors_report_hidden_and_siteless_observations_separately() {
    let source = "app/rank.rs";
    let tests = "app/tests/probe.rs";
    let target = "model/rows.rs";
    let files = [source, tests, target].map(file).to_vec();
    let entities = vec![
        entity("rank", source, 0),
        entity("probe", tests, 0),
        entity("row", target, 0),
    ];
    let relations = vec![
        relation("rank", "row", json!([])),
        relation("probe", "row", json!([[tests, 1, 0, 1, 1]])),
    ];
    let snapshot = build_snapshot(files, entities, vec![], relations, "present", false);
    let graph = snapshot
        .structure(&StructureOptions {
            test_paths: vec![TestPath::DirectoryComponent("tests".into())],
            ..StructureOptions::default()
        })
        .unwrap();
    let neighborhood = graph
        .definition_neighbors("row", Direction::Incoming, TestView::HideTests)
        .unwrap();
    let page = neighborhood.page(PageRequest::default()).unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].key, "rank");
    assert_eq!(
        page.relations,
        SelectionCount {
            shown: 1,
            hidden: 1
        }
    );
    assert_eq!(
        page.sites,
        SelectionCount {
            shown: 0,
            hidden: 1
        }
    );
    let evidence = neighborhood
        .evidence("rank", PageRequest::default())
        .unwrap();
    assert_eq!(evidence.items[0].site, None);
    let hidden = neighborhood
        .evidence("probe", PageRequest::default())
        .unwrap();
    assert_eq!(hidden.items, []);
    assert_eq!(hidden.sites.hidden, 1);
}

#[test]
fn scope_dependencies_distinguish_same_name_targets_and_count_unknowns() {
    let snapshot = nested_fixture(true);
    let options = StructureOptions {
        test_paths: vec![TestPath::DirectoryComponent("tests".into())],
        ..StructureOptions::default()
    };
    let graph = snapshot.structure(&options).unwrap();
    let root = graph.view(StructureQuery::default()).unwrap();
    let crates = open(&graph, child(&root, "crates"));
    let scope = Scope::Node(child(&crates, "crates/app"));
    let query = StructureQuery {
        scope,
        tests: TestView::HideTests,
    };
    let page = graph
        .scope_dependencies(
            query,
            PageRequest {
                offset: 0,
                limit: 1,
            },
        )
        .unwrap();
    assert_eq!(page.items[0].key, "engine");
    assert_eq!(page.items[0].name, "engine");
    assert_eq!(page.items[0].location.range, Range::new(5, 0, 5, 1));
    assert_eq!(
        page.references,
        SelectionCount {
            shown: 3,
            hidden: 1
        }
    );
    assert_eq!(
        page.without_definition,
        SelectionCount {
            shown: 1,
            hidden: 0
        }
    );
    assert_eq!(page.next_offset, Some(1));
    let rest = graph
        .scope_dependencies(
            query,
            PageRequest {
                offset: 1,
                limit: 2,
            },
        )
        .unwrap();
    assert_eq!(rest.items[0].key, "engine-helper");
    assert_eq!(rest.items[0].name, "engine");
    assert_eq!(rest.items[0].location.range, Range::new(8, 0, 8, 1));
    assert_eq!(rest.items[1].key, "extra");
    assert_eq!(rest.next_offset, None);
    let all = graph
        .scope_dependencies(
            StructureQuery {
                tests: TestView::Include,
                ..query
            },
            PageRequest::default(),
        )
        .unwrap();
    assert_eq!(all.items[3].key, "tool");
    let view = graph.view(query).unwrap();
    assert_eq!(
        view.totals.outgoing.shown,
        page.references.shown + page.without_definition.shown
    );
}

fn container(name: &str, path: &str, parent: Option<&str>) -> Value {
    let mut row = entity(name, path, 0);
    row["role"] = json!("container");
    if let Some(parent) = parent {
        row["parent"] = json!(parent);
    }
    row
}

#[test]
fn grouping_suggestions_report_unique_observed_containment_and_leave_default_tree() {
    let files = [
        "src/foo.rs",
        "src/foo/part.rs",
        "src/conflict.rs",
        "src/conflict/child.rs",
        "src/shared.rs",
        "src/shared/child.rs",
    ]
    .map(file)
    .to_vec();
    let mut local = container("inline", "src/foo.rs", Some("foo"));
    local["def"]["name"] = json!([1, 0, 1, 1]);
    let entities = vec![
        container("foo", "src/foo.rs", None),
        local,
        container("part", "src/foo/part.rs", Some("foo")),
        container("left", "src/conflict.rs", None),
        container("right", "src/conflict.rs", None),
        container("child", "src/conflict/child.rs", Some("left")),
        container("shared", "src/shared.rs", None),
        entity("separate-definition", "src/shared.rs", 1),
        container("shared-child", "src/shared/child.rs", Some("shared")),
    ];
    let snapshot = build_snapshot(files, entities, vec![], vec![], "present", true);
    let page = snapshot
        .grouping_suggestions(PageRequest::default())
        .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].owner.key, "foo");
    assert_eq!(page.items[0].owner.definition.file, "src/foo.rs");
    assert_eq!(page.items[0].members[0].key, "part");
    assert_eq!(page.items[0].members[0].definition.file, "src/foo/part.rs");
    assert_eq!(page.withheld_for_overlap, 0);
    let graph = snapshot.structure(&StructureOptions::default()).unwrap();
    let root = graph.view(StructureQuery::default()).unwrap();
    let scope = open(&graph, child(&root, "src"));
    assert_eq!(
        scope
            .nodes()
            .iter()
            .filter(|node| node.info.kind == NodeKind::Group)
            .count(),
        0
    );
}

#[test]
fn grouping_suggestions_keep_the_inner_group_and_count_overlaps_across_pages() {
    let files = ["src/lib.rs", "src/a.rs", "src/a/b.rs", "src/a/b/c.rs"];
    let entities = vec![
        container("lib", files[0], None),
        container("a", files[1], Some("lib")),
        container("b", files[2], Some("a")),
        container("c", files[3], Some("b")),
    ];
    let snapshot = build_snapshot(
        files.map(file).to_vec(),
        entities,
        vec![],
        vec![],
        "present",
        true,
    );
    let first = snapshot
        .grouping_suggestions(PageRequest {
            offset: 0,
            limit: 1,
        })
        .unwrap();
    assert_eq!(first.items[0].owner.key, "b");
    assert_eq!(first.items[0].members[0].key, "c");
    assert_eq!(first.withheld_for_overlap, 1);
    let second = snapshot
        .grouping_suggestions(PageRequest {
            offset: first.next_offset.unwrap(),
            limit: 1,
        })
        .unwrap();
    assert_eq!(second.items[0].owner.key, "lib");
    assert_eq!(second.items[0].members[0].key, "a");
    assert_eq!(second.withheld_for_overlap, 1);
    assert_eq!(second.next_offset, None);
}

#[test]
fn grouping_suggestions_prefer_the_deepest_owner_in_a_three_file_chain() {
    let files = ["src/lib.rs", "src/a.rs", "src/a/b.rs"];
    let entities = vec![
        container("lib", files[0], None),
        container("a", files[1], Some("lib")),
        container("b", files[2], Some("a")),
    ];
    let snapshot = build_snapshot(
        files.map(file).to_vec(),
        entities,
        vec![],
        vec![],
        "present",
        false,
    );
    let page = snapshot
        .grouping_suggestions(PageRequest::default())
        .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].owner.key, "a");
    assert_eq!(page.items[0].members[0].key, "b");
    assert_eq!(page.withheld_for_overlap, 1);
}

#[test]
fn grouping_suggestions_require_concrete_unambiguous_container_anchors() {
    let files = ["a.rs", "b.rs", "c.rs", "d.rs", "e.rs", "f.rs", "g.rs"];
    let mut first = container("first", files[0], None);
    let mut second = container("second", files[1], None);
    first["member_of"] = json!("collision");
    second["member_of"] = json!("collision");
    let entities = vec![
        first,
        second,
        container("child", files[2], Some("first")),
        json!({"key":"collision","name":"Collision","role":"container","group":true,"src":"core:identity"}),
        json!({"key":"declared","name":"Declared","role":"container","src":"scip:fixture",
            "decls":[{"file":files[3],"name":[0,0,0,1]},{"file":files[4],"name":[0,0,0,1]}]}),
        container("declaration-child", files[5], Some("declared")),
        container("parent", files[6], None),
        container("other-child", files[3], Some("parent")),
        json!({"key":"virtual","name":"Virtual","role":"container","parent":"parent",
            "virtual":true,"src":"scip:fixture"}),
    ];
    let snapshot = build_snapshot(
        files.map(file).to_vec(),
        entities,
        vec![],
        vec![],
        "present",
        false,
    );
    let page = snapshot
        .grouping_suggestions(PageRequest::default())
        .unwrap();
    assert_eq!(page.items, []);
    assert_eq!(page.withheld_for_overlap, 0);
}
