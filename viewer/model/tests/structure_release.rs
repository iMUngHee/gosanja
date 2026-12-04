//! Optional checks against the recorded Gosanja 0.4.0 release snapshot.

use std::fs;
use std::path::Path;

use gosanja_viewer_model::structure::{
    Endpoint, ModuleRule, NodeId, Scope, StructureModel, StructureOptions, StructureQuery,
    TestView, View,
};
use gosanja_viewer_model::{Direction, Limits, PageRequest, SnapshotBuilder, SnapshotModel, Table};

const OWNER: &str = "crates/core/src/validate.rs";
const CHILD: &str = "crates/core/src/validate/token_sites.rs";
const DIRECTORY: &str = "crates/core/src/validate";

fn release_snapshot(path: &Path) -> SnapshotModel {
    let manifest = fs::read(path.join("manifest.json")).unwrap();
    let mut builder = SnapshotBuilder::begin(&manifest, Limits::default()).unwrap();
    for table in Table::ALL {
        builder
            .read_table(table, &fs::read(path.join(table.file_name())).unwrap())
            .unwrap();
    }
    builder.finish().unwrap()
}

fn definition_key<'a>(snapshot: &'a SnapshotModel, name: &str, file: &str) -> &'a str {
    &snapshot
        .search(name, PageRequest::default())
        .unwrap()
        .items
        .into_iter()
        .find(|entity| {
            entity.name == name && entity.def.as_ref().is_some_and(|def| def.file == file)
        })
        .unwrap()
        .key
}

fn child(view: &View<'_>, path: &str) -> NodeId {
    view.nodes()
        .iter()
        .find(|node| node.info.path == path)
        .unwrap()
        .info
        .id
}

fn core_src<'a>(graph: &'a StructureModel<'_>) -> View<'a> {
    let mut view = graph.view(StructureQuery::default()).unwrap();
    for path in ["crates", "crates/core", "crates/core/src"] {
        view = graph
            .view(StructureQuery {
                scope: Scope::Node(child(&view, path)),
                ..StructureQuery::default()
            })
            .unwrap();
    }
    view
}

fn pair_counts(view: &View<'_>, first: NodeId, second: NodeId) -> [usize; 2] {
    [(first, second), (second, first)].map(|(from, to)| {
        view.edges()
            .iter()
            .find(|edge| edge.from == Endpoint::Child(from) && edge.to == Endpoint::Child(to))
            .unwrap()
            .references
            .shown
    })
}

#[test]
#[ignore = "requires GOSANJA_STRUCTURE_BASELINE set to a Gosanja 0.4.0 release snapshot"]
fn validate_file_cycle_and_candidate_row_match_recorded_release_evidence() {
    let path = std::env::var_os("GOSANJA_STRUCTURE_BASELINE").expect("release snapshot path");
    let snapshot = release_snapshot(Path::new(&path));
    let rank = definition_key(&snapshot, "rank", "crates/core/src/diff/candidates.rs");
    let candidate = definition_key(&snapshot, "CandidateRow", "crates/schema/src/diff.rs");
    let original = snapshot.structure(&StructureOptions::default()).unwrap();
    let before = core_src(&original);
    let pair = pair_counts(&before, child(&before, OWNER), child(&before, DIRECTORY));
    assert_eq!(pair, [3, 24]);

    let options = StructureOptions {
        modules: [(OWNER, false), (DIRECTORY, true)]
            .map(|(path, prefix)| ModuleRule {
                path: path.into(),
                prefix,
                cluster: "core".into(),
                module: "validate".into(),
            })
            .to_vec(),
        ..StructureOptions::default()
    };
    let grouped = snapshot.structure(&options).unwrap();
    let after = core_src(&grouped);
    assert!(
        after
            .nodes()
            .iter()
            .all(|node| ![OWNER, DIRECTORY].contains(&node.info.path))
    );
    assert_eq!(after.totals.internal, before.totals.internal);
    let inside = grouped
        .view(StructureQuery {
            scope: Scope::Node(child(&after, "validate")),
            ..StructureQuery::default()
        })
        .unwrap();
    let inside_pair = pair_counts(&inside, child(&inside, OWNER), child(&inside, CHILD));
    assert_eq!(inside_pair, pair);
    assert_eq!(
        inside.nodes()[0].order.component,
        inside.nodes()[1].order.component
    );
    println!(
        "validate: directory/file arrows {pair:?} -> folded at src; drill-down file arrows {inside_pair:?}"
    );

    let neighbors = original
        .definition_neighbors(rank, Direction::Outgoing, TestView::Include)
        .unwrap();
    let page = neighbors
        .evidence(candidate, PageRequest::default())
        .unwrap();
    let direct = page.items.iter().filter(|row| row.to == candidate).count();
    let members = page.items.len() - direct;
    assert_eq!([direct, members, page.sites.shown], [2, 11, 13]);
    assert_eq!(page.relations.shown, 11);
    println!(
        "rank -> CandidateRow: {direct} direct + {members} member = {} sites in {} relation rows",
        page.sites.shown, page.relations.shown
    );
}
