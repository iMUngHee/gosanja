use std::collections::BTreeSet;

use gosanja_viewer_model::structure::summary::{
    CycleGroupChange, DependencyGrouping, InventoryModule, MapItemId, MapQuery, PolicyModule,
    ReferenceFilter, Scope, SummaryOptions,
};
use gosanja_viewer_model::{Limits, PageRequest, SnapshotBuilder, SnapshotModel, Table};
use serde_json::{Value, json};

fn fixture(
    files: &[&str],
    definitions: &[(&str, &str, &str)],
    edges: &[(&str, &str)],
) -> SnapshotModel {
    let file_rows: Vec<_> = files
        .iter()
        .map(|file| json!({"path":file,"lines":20,"bytes":30,"sha256":"0".repeat(64)}))
        .collect();
    let entity_rows: Vec<_> = definitions
        .iter()
        .map(|(key, symbol, file)| json!({
            "key":key,"symbol":symbol,"name":key,"role":"callable","def":{"file":file,"name":[0,0,0,1]},
            "src":"scip:fixture"
        }))
        .collect();
    let references: Vec<_> = edges
        .iter()
        .enumerate()
        .map(|(line, (from, to))| {
            let file = definitions.iter().find(|(key, _, _)| key == from).unwrap().2;
            json!({"from":from,"to":to,"rel":"ref","src":"core:reference-in-body","sites":[[file,line,0,line,1]]})
        })
        .collect();
    snapshot(file_rows, entity_rows, references)
}

fn snapshot(
    file_rows: Vec<Value>,
    entity_rows: Vec<Value>,
    references: Vec<Value>,
) -> SnapshotModel {
    let manifest = json!({
        "format":"gosanja-snapshot","schema":"0.9","tool":{"name":"gosanja","version":"fixture"},
        "project":{"name":"summary-comparison-test"},"scopes":[{"path":".","indexers":[],
            "layers":{"base":"present","syntax":"not-requested","build":"not-requested","calls":"not-requested"},
            "builds":[]}],
        "counts":{"files":file_rows.len(),"entities":entity_rows.len(),"relations":references.len(),
             "externals":0,"targets":0,"syntax":0,"gaps":0,"dropped_local_references":0}
    });
    let mut builder =
        SnapshotBuilder::begin(&serde_json::to_vec(&manifest).unwrap(), Limits::default()).unwrap();
    for (table, rows) in [
        (Table::Files, file_rows),
        (Table::Entities, entity_rows),
        (Table::Externals, vec![]),
        (Table::Targets, vec![]),
        (Table::Relations, references),
        (Table::Syntax, vec![]),
        (Table::Gaps, vec![]),
    ] {
        let text: String = rows
            .iter()
            .map(Value::to_string)
            .map(|row| row + "\n")
            .collect();
        builder.read_table(table, text.as_bytes()).unwrap();
    }
    builder.finish().unwrap()
}

#[test]
fn named_directory_sites_exclude_descendants_in_a_collapsed_map_line() {
    let definitions = [
        ("a", "idx . p 1 a.", "app/a.rs"),
        ("b", "idx . p 1 b.", "app/sub/b.rs"),
        ("c", "idx . p 1 c.", "lib/c.rs"),
    ];
    let files: Vec<_> = definitions.iter().map(|(_, _, file)| *file).collect();
    let previous = fixture(&files, &definitions, &[("a", "c")]);
    let current = fixture(&files, &definitions, &[("b", "c")]);
    let previous = previous.summary(SummaryOptions::default()).unwrap();
    let current = current.summary(SummaryOptions::default()).unwrap();
    for (summary, expected) in [(&previous, 1), (&current, 0)] {
        let view = summary.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
        let key = ("app", "lib");
        let aggregate = view.filtered_map(MapQuery::default());
        assert_eq!(aggregate.dependencies.len(), 1);
        assert_eq!(aggregate.dependencies[0].from, MapItemId::Directory("app"));
        assert_eq!(aggregate.dependencies[0].to, MapItemId::Directory("lib"));
        assert_eq!(aggregate.dependencies[0].references(), 1);
        assert_eq!(view.named_directory_counts([key], &[])[&key], expected);
        assert_eq!(
            view.named_directory_dependency("app", "lib", DependencyGrouping::DependingFile, &[])
                .references,
            expected
        );
    }
}

#[test]
fn split_and_merge_leave_components_unmatched_and_never_pair_by_directory() {
    let definitions = [
        ("a", "idx . p 1 a.", "src/a.rs"),
        ("b", "idx . p 1 b.", "src/b.rs"),
        ("c", "idx . p 1 c.", "src/c.rs"),
        ("d", "idx . p 1 d.", "src/d.rs"),
        ("e", "idx . p 1 e.", "src/e.rs"),
        ("f", "idx . p 1 f.", "src/f.rs"),
        ("g", "idx . p 1 g.", "src/g.rs"),
        ("h", "idx . p 1 h.", "src/h.rs"),
    ];
    let files: Vec<_> = definitions.iter().map(|(_, _, file)| *file).collect();
    let before = fixture(
        &files,
        &definitions,
        &[
            ("a", "b"),
            ("b", "a"),
            ("b", "c"),
            ("c", "b"),
            ("c", "d"),
            ("d", "c"),
            ("e", "f"),
            ("f", "e"),
        ],
    );
    let after = fixture(
        &files,
        &definitions,
        &[
            ("a", "b"),
            ("b", "a"),
            ("c", "d"),
            ("d", "c"),
            ("g", "h"),
            ("h", "g"),
        ],
    );
    let old = before.summary(SummaryOptions::default()).unwrap();
    let new = after.summary(SummaryOptions::default()).unwrap();
    let old = old.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
    let new = new.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
    let comparison = old.compare(&new);
    let rows = comparison.cycle_groups.unwrap();
    let first = rows
        .page(PageRequest {
            offset: 0,
            limit: 2,
        })
        .unwrap();
    assert_eq!(first.total, 5);
    assert_eq!(first.next_offset, Some(2));
    let all = rows.page(PageRequest::default()).unwrap().items;
    assert!(matches!(&all[..], [
        CycleGroupChange::AmbiguousCurrent(first_split), CycleGroupChange::AmbiguousCurrent(second_split),
        CycleGroupChange::Added(added), CycleGroupChange::AmbiguousPrevious(merged),
        CycleGroupChange::Removed(removed)
    ] if first_split.files == 2 && second_split.files == 2 && added.files == 2
        && merged.files == 4 && removed.files == 2
        && first_split.first_files == [Some("src/a.rs"), Some("src/b.rs")]
        && second_split.first_files == [Some("src/c.rs"), Some("src/d.rs")]
        && merged.first_files == [Some("src/a.rs"), Some("src/b.rs")]));
    let reversed = new
        .compare(&old)
        .cycle_groups
        .unwrap()
        .page(PageRequest::default())
        .unwrap();
    assert!(matches!(&reversed.items[..], [
        CycleGroupChange::AmbiguousCurrent(a), CycleGroupChange::Added(_),
        CycleGroupChange::AmbiguousPrevious(b), CycleGroupChange::AmbiguousPrevious(c),
        CycleGroupChange::Removed(_)
    ] if a.files == 4 && b.files == 2 && c.files == 2));
}

#[test]
fn growth_uses_shared_files_and_inventory_counts_each_item_once() {
    let before = fixture(
        &["app/a.rs", "app/b.rs", "lib/c.rs", "lib/old.rs"],
        &[
            ("a", "idx cargo our 1 a.", "app/a.rs"),
            ("b", "idx cargo our 1 b.", "app/b.rs"),
            ("c", "idx cargo our 1 c.", "lib/c.rs"),
            ("old", "idx cargo our 1 old.", "lib/old.rs"),
        ],
        &[],
    );
    let after = fixture(
        &["app/a.rs", "app/b.rs", "lib/c.rs", "lib/new.rs"],
        &[
            ("a2", "idx cargo our 2 a.", "app/a.rs"),
            ("b2", "idx cargo our 2 b.", "app/b.rs"),
            ("c2", "idx cargo our 2 c.", "lib/c.rs"),
            ("new", "idx cargo our 2 new.", "lib/new.rs"),
        ],
        &[("c2", "b2"), ("c2", "a2"), ("b2", "new"), ("a2", "new")],
    );
    let modules = [
        PolicyModule {
            name: "first",
            declaration: "first",
            files: &["app/a.rs", "lib/new.rs"],
        },
        PolicyModule {
            name: "second",
            declaration: "second",
            files: &["lib/new.rs"],
        },
    ];
    let old = before.summary(SummaryOptions::default()).unwrap();
    let new = after
        .summary(SummaryOptions {
            modules: &modules,
            test_files: None,
        })
        .unwrap();
    let old = old.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
    let new = new.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
    let comparison = old.compare(&new);
    let growth = comparison
        .file_fan_in_growth
        .unwrap()
        .page(PageRequest::default())
        .unwrap();
    assert_eq!(
        growth
            .items
            .iter()
            .map(|r| (r.file, r.previous, r.current))
            .collect::<Vec<_>>(),
        [("app/a.rs", 0, 1), ("app/b.rs", 0, 1)],
    );
    let inventory = comparison.inventory.unwrap();
    assert_eq!((inventory.files_added, inventory.files_removed), (1, 1));
    assert_eq!(
        (inventory.definitions_added, inventory.definitions_removed),
        (1, 1)
    );
    let groups = inventory.groups.page(PageRequest::default()).unwrap();
    assert_eq!(groups.total, 2);
    assert_eq!(groups.items[0].module, InventoryModule::Unassigned);
    assert_eq!(groups.items[1].module, InventoryModule::Ambiguous);
    assert_eq!(
        groups.items[0]
            .files_removed
            .page(PageRequest::default())
            .unwrap()
            .items,
        ["lib/old.rs"]
    );
    assert_eq!(
        groups.items[1]
            .files_added
            .page(PageRequest::default())
            .unwrap()
            .items,
        ["lib/new.rs"]
    );
}

/// A snapshot of collision groups, each member written as its group, file, kind and line.
fn collisions(sha256: &str, members: &[(&str, &str, &str, usize)]) -> SnapshotModel {
    let files: BTreeSet<_> = members.iter().map(|(_, file, _, _)| *file).collect();
    let groups: BTreeSet<_> = members.iter().map(|(group, ..)| *group).collect();
    let mut entities: Vec<_> = members
        .iter()
        .map(|(group, file, kind, line)| {
            json!({
                "key":format!("{group}~{file}~{kind}~{line}"),"symbol":format!("idx cargo our 1 {group}."),
                "name":group,"kind":kind,"role":"callable","member_of":group,"key_stability":"positional",
                "def":{"file":file,"name":[line,0,line,1]},"src":"scip:fixture"
            })
        })
        .collect();
    entities.extend(groups.iter().map(|group| {
        json!({
            "key":group,"symbol":format!("idx cargo our 1 {group}."),"name":group,"role":"callable",
            "group":true,"src":"scip:fixture"
        })
    }));
    snapshot(
        files
            .iter()
            .map(|file| json!({"path":file,"lines":20,"bytes":30,"sha256":sha256}))
            .collect(),
        entities,
        vec![],
    )
}

#[test]
fn an_edited_file_keeps_only_the_one_member_of_a_kind_on_each_side() {
    let unmatched = |old: &[_], new: &[_], edited: bool| {
        let before = collisions(&"0".repeat(64), old);
        let after = collisions(&if edited { "1" } else { "0" }.repeat(64), new);
        let old = before.summary(SummaryOptions::default()).unwrap();
        let new = after.summary(SummaryOptions::default()).unwrap();
        let old = old.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
        let new = new.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
        let inventory = old.compare(&new).inventory.unwrap();
        (inventory.definitions_added, inventory.definitions_removed)
    };
    let a = |kind, line| ("main", "a.rs", kind, line);
    let b = |kind, line| ("main", "b.rs", kind, line);

    let edited = true;
    assert_eq!(
        unmatched(&[a("fn", 1), b("fn", 1)], &[a("fn", 4), b("fn", 1)], edited),
        (0, 0)
    );
    assert_eq!(
        unmatched(
            &[a("fn", 1), a("mod", 2)],
            &[a("fn", 4), a("mod", 5)],
            edited
        ),
        (0, 0)
    );
    assert_eq!(
        unmatched(&[a("fn", 1), a("fn", 2)], &[a("fn", 1), a("fn", 2)], edited),
        (2, 2)
    );
    assert_eq!(
        unmatched(&[a("fn", 1), b("fn", 1)], &[a("fn", 1), a("fn", 2)], edited),
        (2, 2)
    );
    assert_eq!(
        unmatched(&[a("fn", 1), a("fn", 2)], &[a("fn", 1), b("fn", 1)], edited),
        (2, 2)
    );
    assert_eq!(
        unmatched(
            &[a("fn", 1), b("fn", 1)],
            &[a("fn", 1), b("mod", 1)],
            edited
        ),
        (1, 1)
    );

    // The same bytes tell the members of one kind apart by their ranges.
    assert_eq!(
        unmatched(
            &[a("fn", 1), a("fn", 2)],
            &[a("fn", 1), a("fn", 2)],
            !edited
        ),
        (0, 0)
    );
    assert_eq!(
        unmatched(
            &[a("fn", 1), b("fn", 1)],
            &[a("fn", 4), b("fn", 1)],
            !edited
        ),
        (1, 1)
    );
}
