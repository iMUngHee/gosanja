//! Optional checks against the recorded Gosanja 0.4.0 release snapshot.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use gosanja_schema::snapshot::{EntityRow, Rel, RelationRow};
use gosanja_viewer_model::structure::{
    Endpoint, ModuleRule, NodeId, Scope, StructureModel, StructureOptions, StructureQuery,
    TestView, View,
};
use gosanja_viewer_model::{Direction, Limits, PageRequest, SnapshotBuilder, SnapshotModel, Table};
use serde_json::Value;

const OWNER: &str = "crates/core/src/validate.rs";
const CHILD: &str = "crates/core/src/validate/token_sites.rs";
const DIRECTORY: &str = "crates/core/src/validate";

fn release_snapshot(path: &Path) -> (SnapshotModel, String, String) {
    let entities = fs::read_to_string(path.join(Table::Entities.file_name())).unwrap();
    let parsed: Vec<EntityRow> = entities
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let key = |name, file| {
        parsed
            .iter()
            .find(|entity| {
                entity.name == name && entity.def.as_ref().is_some_and(|def| def.file == file)
            })
            .unwrap()
            .key
            .clone()
    };
    let rank = key("rank", "crates/core/src/diff/candidates.rs");
    let candidate = key("CandidateRow", "crates/schema/src/diff.rs");
    let modules: BTreeSet<_> = parsed
        .iter()
        .filter(|entity| entity.kind.as_deref() == Some("rust:module"))
        .map(|entity| entity.key.as_str())
        .collect();

    let relations = fs::read_to_string(path.join(Table::Relations.file_name())).unwrap();
    let rows: Vec<_> = relations
        .lines()
        .filter(|line| {
            let row: RelationRow = serde_json::from_str(line).unwrap();
            row.rel != Rel::Ref || !modules.contains(row.to.as_str())
        })
        .collect();
    let mut filtered = rows.join("\n");
    filtered.push('\n');
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(path.join("manifest.json")).unwrap()).unwrap();
    manifest["counts"]["relations"] = rows.len().into();
    let mut builder =
        SnapshotBuilder::begin(&serde_json::to_vec(&manifest).unwrap(), Limits::default()).unwrap();
    for table in Table::ALL {
        match table {
            Table::Relations => builder.read_table(table, filtered.as_bytes()).unwrap(),
            Table::Entities => builder.read_table(table, entities.as_bytes()).unwrap(),
            _ => builder
                .read_table(table, &fs::read(path.join(table.file_name())).unwrap())
                .unwrap(),
        }
    }
    (builder.finish().unwrap(), rank, candidate)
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
    let (snapshot, rank, candidate) = release_snapshot(Path::new(&path));
    let original = snapshot.structure(&StructureOptions::default()).unwrap();
    let before = core_src(&original);
    let pair = pair_counts(&before, child(&before, OWNER), child(&before, DIRECTORY));
    assert_eq!(pair, [1, 22]);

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
        .definition_neighbors(&rank, Direction::Outgoing, TestView::Include)
        .unwrap();
    let page = neighbors
        .evidence(&candidate, PageRequest::default())
        .unwrap();
    let direct = page.items.iter().filter(|row| row.to == candidate).count();
    let members = page.items.len() - direct;
    assert_eq!([direct, members, page.sites.shown], [2, 11, 13]);
    println!(
        "rank -> CandidateRow: {direct} direct + {members} member = {} sites",
        page.sites.shown
    );
}
