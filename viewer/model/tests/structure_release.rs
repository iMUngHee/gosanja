//! Optional checks against recorded Gosanja release snapshots.

use std::fs;
use std::path::Path;

use gosanja_viewer_model::structure::summary::{
    CycleGroupChange, DependencyGrouping, DependencySelection, PolicyModule, PolicyTestFiles,
    ReferenceFilter, Scope as SummaryScope, Summary, SummaryOptions, SummaryView,
};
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

const TEST_PATTERN: &str = r"(^|/)tests/|/tests\.rs$|_test\.go$";
const MODULES: [(&str, &str); 5] = [
    ("gosanja", "crates/cli/"),
    ("gosanja-core", "crates/core/"),
    ("gosanja-schema", "crates/schema/"),
    ("gosanja-structure-graph", "crates/structure-graph/"),
    ("gosanja-adapter-rust", "adapters/rust/"),
];

struct PolicyFiles {
    paths: Vec<String>,
}

impl PolicyFiles {
    fn read(root: &Path) -> Self {
        let paths = fs::read_to_string(root.join(Table::Files.file_name()))
            .unwrap()
            .lines()
            .map(|row| {
                serde_json::from_str::<gosanja_schema::snapshot::FileRow>(row)
                    .unwrap()
                    .path
            })
            .collect();
        Self { paths }
    }

    fn marked_tests(&self) -> Vec<&str> {
        self.paths
            .iter()
            .map(String::as_str)
            .filter(|path| {
                path.rsplit('/')
                    .skip(1)
                    .any(|component| component == "tests")
                    || path.ends_with("/tests.rs")
                    || path.ends_with("_test.go")
            })
            .collect()
    }

    fn modules(&self) -> Vec<Vec<&str>> {
        MODULES
            .iter()
            .map(|(_, prefix)| {
                self.paths
                    .iter()
                    .map(String::as_str)
                    .filter(|path| {
                        path.starts_with(prefix)
                            && !path.starts_with("adapters/rust/analyser/vendor/")
                    })
                    .collect()
            })
            .collect()
    }
}

fn release_summary<'a>(snapshot: &'a SnapshotModel, path: &Path) -> Summary<'a> {
    let files = PolicyFiles::read(path);
    let policy_test_paths = files.marked_tests();
    let members = files.modules();
    let modules: Vec<_> = MODULES
        .iter()
        .zip(&members)
        .map(|(&(name, selector), files)| PolicyModule {
            name,
            declaration: selector,
            files,
        })
        .collect();
    snapshot
        .summary(SummaryOptions {
            modules: &modules,
            test_files: Some(PolicyTestFiles {
                rule: "workspace-package-layering",
                pattern: TEST_PATTERN,
                files: &policy_test_paths,
            }),
        })
        .unwrap()
}

fn check_summary_counts(
    snapshot: &Summary<'_>,
    excluded: [usize; 6],
    included: [usize; 6],
    gaps: usize,
) {
    for (filter, expected) in [
        (ReferenceFilter::ExcludeTests, excluded),
        (ReferenceFilter::All, included),
    ] {
        let view = snapshot.view(SummaryScope::Snapshot, filter).unwrap();
        let cycles = view.cycle_counts();
        let fan_in = view
            .file_fan_in(PageRequest {
                offset: 0,
                limit: 200,
            })
            .unwrap();
        let sources = fan_in
            .items
            .iter()
            .find(|row| row.item == "crates/schema/src/snapshot.rs")
            .unwrap();
        let counts = view.counts();
        let observed = [
            counts.files,
            cycles.participating_files,
            cycles.files_in_cycles,
            cycles.groups,
            cycles.largest,
            sources.depending_files,
        ];
        assert_eq!(observed, expected);
        assert_eq!(
            view.gap_rows(None, PageRequest::default()).unwrap().total,
            gaps
        );
        let kinds = view.gap_kinds();
        assert_eq!(kinds.iter().map(|kind| kind.rows).sum::<usize>(), gaps);
        for kind in kinds {
            let files = view
                .gap_files(
                    kind.kind,
                    PageRequest {
                        offset: 0,
                        limit: 200,
                    },
                )
                .unwrap();
            assert_eq!(files.next_offset, None);
            assert_eq!(
                files.items.iter().map(|file| file.rows).sum::<usize>(),
                kind.rows
            );
        }
        println!(
            "{filter:?}: {observed:?}; gaps {gaps}; placed definitions {}",
            counts.definitions
        );
    }
}

fn check_snapshot_panel(view: &SummaryView<'_, '_>, expected: [usize; 5]) {
    let selected = DependencySelection::File("crates/schema/src/snapshot.rs");
    let incoming = view
        .dependencies(
            selected,
            Direction::Incoming,
            DependencyGrouping::DependingFile,
        )
        .unwrap();
    let outgoing = view
        .dependencies(
            selected,
            Direction::Outgoing,
            DependencyGrouping::ReferencedDefinition,
        )
        .unwrap();
    let observed = [
        view.item_counts(selected).unwrap().definitions,
        incoming.references,
        incoming.groups(PageRequest::default()).unwrap().total,
        outgoing.references,
        outgoing.groups(PageRequest::default()).unwrap().total,
    ];
    assert_eq!(observed, expected);
    println!(
        "snapshot.rs [definitions, incoming sites, source files, outgoing sites, target definitions]: {observed:?}"
    );
}

fn historical_paths() -> (std::path::PathBuf, std::path::PathBuf) {
    let old = std::env::var_os("GOSANJA_SUMMARY_BASELINE_OLD").expect("old release snapshot path");
    let new = std::env::var_os("GOSANJA_SUMMARY_BASELINE_NEW").expect("new release snapshot path");
    (old.into(), new.into())
}

#[test]
#[ignore = "requires GOSANJA_SUMMARY_BASELINE_OLD and GOSANJA_SUMMARY_BASELINE_NEW release snapshots"]
fn historical_summary_matches_both_release_captures() {
    let (older_path, newer_path) = historical_paths();
    let old = older_path.as_path();
    let new = newer_path.as_path();
    let older = release_snapshot(old);
    let newer = release_snapshot(new);

    let began = std::time::Instant::now();
    let previous = release_summary(&older, old);
    let current = release_summary(&newer, new);
    println!("built both Summary projections in {:?}", began.elapsed());

    for (snapshot, excluded, included, gaps) in [
        (
            &previous,
            [108, 68, 22, 5, 13, 33],
            [108, 102, 23, 5, 14, 44],
            4682,
        ),
        (
            &current,
            [194, 96, 31, 6, 16, 43],
            [194, 184, 32, 6, 17, 60],
            5444,
        ),
    ] {
        check_summary_counts(snapshot, excluded, included, gaps);
    }

    let previous_view = previous
        .view(SummaryScope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    let current_view = current
        .view(SummaryScope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    check_snapshot_panel(&previous_view, [260, 1978, 33, 36, 12]);
    check_snapshot_panel(&current_view, [260, 2009, 43, 36, 12]);
    let began = std::time::Instant::now();
    let comparison = previous_view.compare(&current_view);
    let cycle_files = comparison.cycle_files.as_ref().unwrap();
    assert_eq!(
        (cycle_files.added.len(), cycle_files.removed.len()),
        (12, 3)
    );
    let directory = comparison.directory_directions.changes.as_ref().unwrap();
    assert_eq!(
        (
            comparison.directory_directions.observed.previous,
            comparison.directory_directions.observed.current
        ),
        (33, 62)
    );
    assert_eq!((directory.added.len(), directory.removed.len()), (32, 3));
    let modules = comparison.module_directions.changes.as_ref().unwrap();
    assert_eq!(
        (
            comparison.module_directions.observed.previous,
            comparison.module_directions.observed.current
        ),
        (6, 6)
    );
    assert_eq!((modules.added.len(), modules.removed.len()), (0, 0));
    println!(
        "comparison in {:?}: cycles +12/-3; directory pairs +32/-3; module pairs 6 to 6",
        began.elapsed()
    );
}

#[test]
#[ignore = "requires GOSANJA_SUMMARY_BASELINE_OLD and GOSANJA_SUMMARY_BASELINE_NEW release snapshots"]
fn historical_detailed_summary_uses_observed_changes() {
    let (older_path, newer_path) = historical_paths();
    let older = release_snapshot(&older_path);
    let newer = release_snapshot(&newer_path);
    let previous = release_summary(&older, &older_path);
    let current = release_summary(&newer, &newer_path);
    let previous = previous
        .view(SummaryScope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    let current = current
        .view(SummaryScope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    let comparison = previous.compare(&current);
    let cycle_groups = comparison
        .cycle_groups
        .unwrap()
        .page(PageRequest::default())
        .unwrap();
    for (directory, before, after) in [
        ("crates/core/src", 13, 16),
        ("crates/schema/src", 2, 2),
        ("adapters/rust/src/build", 2, 4),
    ] {
        assert!(cycle_groups.items.iter().any(|row| matches!(
            row, CycleGroupChange::Matched { previous, current }
                if previous.directory == directory && current.directory == directory
                    && previous.files == before && current.files == after
        )));
    }
    let split: Vec<_> = cycle_groups
        .items
        .iter()
        .filter_map(|row| match row {
            CycleGroupChange::AmbiguousCurrent(group)
                if group.directory == "crates/cli/src/structure" =>
            {
                Some(group.files)
            }
            _ => None,
        })
        .collect();
    assert_eq!(split, [5, 2]);
    assert!(cycle_groups.items.iter().any(|row| matches!(
        row, CycleGroupChange::AmbiguousPrevious(group)
            if group.directory == "crates/cli/src/structure" && group.files == 3
    )));
    assert!(cycle_groups.items.iter().any(|row| matches!(
        row, CycleGroupChange::Added(group)
            if group.directory == "adapters/rust/src/base" && group.files == 2
    )));
    let growth = comparison
        .file_fan_in_growth
        .unwrap()
        .page(PageRequest {
            offset: 0,
            limit: 3,
        })
        .unwrap();
    assert_eq!(
        growth
            .items
            .iter()
            .map(|row| (row.file, row.previous, row.current))
            .collect::<Vec<_>>(),
        [
            ("crates/schema/src/snapshot.rs", 33, 43),
            ("crates/cli/src/structure.rs", 5, 14),
            ("crates/core/src/validate.rs", 12, 20),
        ],
    );
    let inventory = comparison.inventory.unwrap();
    assert_eq!((inventory.files_added, inventory.files_removed), (88, 2));
    assert_eq!(
        (inventory.definitions_added, inventory.definitions_removed),
        (1239, 816)
    );
    assert_eq!(
        inventory.definitions_added + comparison.definitions.previous,
        inventory.definitions_removed + comparison.definitions.current
    );
    println!(
        "placed definitions: +{}/-{}",
        inventory.definitions_added, inventory.definitions_removed
    );
}

#[test]
#[ignore = "requires the two captured release snapshot paths"]
fn paired_map_matches_cli_release_scope() {
    use gosanja_viewer_model::structure::summary::MapQuery;
    let paths = [
        "GOSANJA_SUMMARY_BASELINE_OLD",
        "GOSANJA_SUMMARY_BASELINE_NEW",
    ]
    .map(|key| std::env::var_os(key).expect("captured release snapshot"));
    let [previous, current] = paths
        .each_ref()
        .map(|path| release_snapshot(Path::new(path)));
    let previous_summary = release_summary(&previous, Path::new(&paths[0]));
    let current_summary = release_summary(&current, Path::new(&paths[1]));
    let [old, new] = [&previous_summary, &current_summary].map(|side| {
        side.view(
            SummaryScope::Directory("crates/cli/src"),
            ReferenceFilter::ExcludeTests,
        )
        .unwrap()
    });
    let pair = old.compare_map(&new, MapQuery::default());
    let items = [
        pair.item_counts.previous.unwrap(),
        pair.item_counts.current.unwrap(),
    ];
    let directions = [
        pair.direction_counts.previous.unwrap(),
        pair.direction_counts.current.unwrap(),
        pair.direction_counts.added.unwrap(),
        pair.direction_counts.removed.unwrap(),
    ];
    assert!(pair.item_issues.is_empty(), "{:?}", pair.item_issues);
    assert!(
        pair.direction_issues.is_empty(),
        "{:?}",
        pair.direction_issues
    );
    println!("items: {items:?}; directions (old, new, added, gone): {directions:?}");
    assert_eq!(items, [4, 8]);
    assert_eq!(directions, [5, 17, 13, 1]);
}
