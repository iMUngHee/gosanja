use std::fmt::Write;

use gosanja_schema::position::Range;
use gosanja_schema::snapshot::{Layer, LayerState};
use gosanja_viewer_model::structure::{
    Endpoint, NodeId, Scope, SelectionCount, SiteBasis, StructureError, StructureOptions,
    StructureQuery, TestView, View,
};
use gosanja_viewer_model::{
    CoverageIssue, CoverageStatus, Limits, PageRequest, SnapshotBuilder, SnapshotModel, Table,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const MAIN: &[u8] = b"zero\none\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n";

fn fixture(reversed: bool, base: &str) -> SnapshotModel {
    let mut digest = String::new();
    for byte in Sha256::digest(MAIN) {
        write!(digest, "{byte:02x}").unwrap();
    }
    let file = |path| json!({"path":path,"lines":11,"bytes":MAIN.len(),"sha256":digest});
    let mut probe = file("app/probe.rs");
    probe["test"] = json!("file");
    let mut files = vec![
        file("app/main.rs"),
        probe,
        file("app/util.rs"),
        file("core/lib.rs"),
        file("api/contracts.rs"),
    ];
    let entity = |name, file, line| {
        json!({
            "key":name,"symbol":name,"name":name,"role":"callable",
            "def":{"file":file,"name":[line,0,line,1]},"src":"scip:fixture"
        })
    };
    let mut entities = vec![
        entity("main", "app/main.rs", 0),
        entity("helper", "app/main.rs", 1),
        entity("probe", "app/probe.rs", 0),
        entity("util", "app/util.rs", 0),
        entity("core", "core/lib.rs", 0),
        entity("api", "api/contracts.rs", 0),
        json!({"key":"ghost","name":"ghost","virtual":true,"src":"scip:fixture"}),
    ];
    let relation = |from, to, sites: Value| json!({"from":from,"to":to,"rel":"ref","sites":sites,"src":"core:reference-in-body"});
    let mut relations = vec![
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
    if reversed {
        files.reverse();
        entities.reverse();
        relations.reverse();
    }
    let mut loader = SnapshotBuilder::begin(&serde_json::to_vec(&json!({
        "format":"gosanja-snapshot","schema":"0.9","tool":{"name":"gosanja","version":"fixture"},
        "project":{"name":"structure-test"},"scopes":[{"path":".","indexers":[],
            "layers":{"base":base,"syntax":"not-requested","build":"present","calls":"not-requested"},"builds":[]}],
        "counts":{"files":files.len(),"entities":entities.len(),"externals":1,"relations":relations.len(),
            "syntax":0,"gaps":0,"targets":0,"dropped_local_references":0}
    })).unwrap(), Limits::default()).unwrap();
    let externals = vec![
        json!({"key":"outside","symbol":"outside","package":{"manager":"fixture","name":"dependency","version":"1"},"src":"scip:fixture"}),
    ];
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

fn module(view: &View<'_>, path: &str) -> usize {
    let NodeId::Module(id) = view
        .nodes()
        .iter()
        .find(|node| node.path == path)
        .unwrap()
        .id
    else {
        panic!("the root child is a module");
    };
    id
}

#[test]
fn scope_graph_preserves_cycles_card_counts_and_both_boundary_directions() {
    let snapshot = fixture(false, "present");
    let graph = snapshot.structure(&StructureOptions::default()).unwrap();
    let root = graph.view(StructureQuery::default()).unwrap();
    assert_eq!(
        root.nodes()
            .iter()
            .map(|node| node.path)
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
            scope: Scope::Module(module(&root, "app")),
            ..StructureQuery::default()
        })
        .unwrap();
    assert_eq!(
        view.nodes()
            .iter()
            .map(|node| node.path)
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
        .find(|edge| edge.from == Endpoint::Outside)
        .unwrap();
    assert_eq!(incoming.to, Endpoint::Child(view.nodes()[2].id));
    let page = view
        .edge_sites(incoming.id, PageRequest::default())
        .unwrap();
    assert_eq!(page.items[0].site.file(), "core/lib.rs");
    let outgoing: Vec<_> = view
        .edges()
        .iter()
        .filter(|edge| edge.to == Endpoint::Outside)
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
    let app = Endpoint::Child(NodeId::Module(module(&root, "app")));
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
    let app = module(&root, "app");
    for scope in [Scope::Root, Scope::Module(app)] {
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
        .find(|edge| edge.from == Endpoint::Child(NodeId::Module(app)))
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
                scope: Scope::Module(usize::MAX),
                ..StructureQuery::default()
            })
            .unwrap_err(),
        StructureError::UnknownModule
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
