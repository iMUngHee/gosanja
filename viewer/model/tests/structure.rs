use std::fmt::Write;

use gosanja_schema::position::Range;
use gosanja_schema::snapshot::{Layer, LayerState};
use gosanja_viewer_model::structure::{
    Endpoint, ModuleRule, NodeId, NodeKind, Scope, SelectionCount, SiteBasis, StructureError,
    StructureOptions, StructureQuery, TestPath, TestView, View,
};
use gosanja_viewer_model::{
    CoverageIssue, CoverageStatus, Limits, PageRequest, SnapshotBuilder, SnapshotModel, Table,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const MAIN: &[u8] = b"zero\none\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n";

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
    mut files: Vec<Value>,
    mut entities: Vec<Value>,
    externals: Vec<Value>,
    mut relations: Vec<Value>,
    base: &str,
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
            "layers":{"base":base,"syntax":"not-requested","build":"present","calls":"not-requested"},"builds":[]}],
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
    let entities = vec![
        entity("main", MAIN_FILE, 0),
        entity("util", UTIL, 0),
        entity("probe", PROBE, 0),
        entity("engine", CORE, 5),
        entity("engine-helper", CORE, 8),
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
    let id = child(&root, "Application");
    let info = graph.node(id).unwrap();
    assert_eq!(info.kind, NodeKind::Group);
    assert_eq!(info.cluster, "Workspace");
    assert_eq!(info.parent, Some(root.scope.id));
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
