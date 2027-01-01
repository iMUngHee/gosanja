use std::fmt::Write;

use gosanja_schema::snapshot::{GapKind, Layer, LayerState};
use gosanja_viewer_model::diff::TestView;
use gosanja_viewer_model::structure::summary::{
    ComparisonIssue, CycleCounts, DependencyGrouping, DependencyItem, DependencySelection,
    ItemCounts, MapGrouping, MapItemId, MapQuery, PolicyModule, PolicyTestFiles, ReferenceBasis,
    ReferenceFilter, Scope, Summary, SummaryError, SummaryOptions, SummaryView,
};
use gosanja_viewer_model::structure::summary::{
    DeclaredDirection, EvidenceScope, GroupMembership, ObservationKind, ObservedDirection,
    PermissionScope, PolicyFindings, PolicyRule, PolicyRuleKind, PolicyScope, PolicySite,
    PolicyStatus, PolicyViolation, ViolationDirection, ViolationKind,
};
use gosanja_viewer_model::{
    Direction, FileSelection, Limits, PageRequest, SnapshotBuilder, SnapshotModel, Table,
};
use serde_json::{Value, json};

const A: &str = "app/a.rs";
const B: &str = "app/b.rs";
const C: &str = "lib/c.rs";
const TEST: &str = "lib/tests/check.rs";
const TEST_RS: &str = "other/tests.rs";
const TEST_GO: &str = "other/case_test.go";
const UNUSED: &str = "lib/unused.rs";
const PATTERN: &str = r"(^|/)tests/|/tests\.rs$|_test\.go$";
const TEST_PATHS: [&str; 3] = [TEST, TEST_RS, TEST_GO];

fn fixture(join_cycle: bool, tool: &str, syntax: &str) -> SnapshotModel {
    fixture_with_gaps(
        join_cycle,
        tool,
        syntax,
        vec![
            json!({"gap":"unattributed-references","file":A,"count":12,"src":"core:fixture"}),
            json!({"gap":"position-out-of-range","file":C,"src":"core:fixture"}),
            json!({"gap":"document-outside-root","src":"core:fixture"}),
        ],
    )
}

fn fixture_with_gaps(
    join_cycle: bool,
    tool: &str,
    syntax: &str,
    gaps: Vec<Value>,
) -> SnapshotModel {
    fixture_with_files_and_gaps(join_cycle, tool, syntax, &[], &[], Vec::new(), gaps)
}

fn fixture_with_files_and_gaps(
    join_cycle: bool,
    tool: &str,
    syntax: &str,
    extra_files: &[&str],
    attributes: &[(&str, &str, &str)],
    targets: Vec<Value>,
    gaps: Vec<Value>,
) -> SnapshotModel {
    let files: Vec<_> = [A, B, C, TEST, TEST_RS, TEST_GO, UNUSED]
        .into_iter()
        .chain(extra_files.iter().copied())
        .map(|path| {
            let mut row = json!({"path":path,"lines":20,"bytes":100,"sha256":"0".repeat(64)});
            if path == TEST || path == "script/index.ts" {
                row["test"] = json!("file");
            }
            if path == "script/main.ts" {
                row["targets"] = json!(["script-build"]);
            }
            row
        })
        .collect();
    let mut entities: Vec<_> = [
        ("a", A, 0),
        ("b", B, 0),
        ("c", C, 0),
        ("c2", C, 1),
        ("t", TEST, 0),
        ("r", TEST_RS, 0),
        ("g", TEST_GO, 0),
    ]
    .into_iter()
    .map(|(key, file, line)| {
        json!({"key":key,"symbol":key,"name":key,"role":"callable",
            "def":{"file":file,"name":[line,0,line,1]},"src":"scip:fixture"})
    })
    .collect();
    for &(key, attribute, value) in attributes {
        let entity = entities
            .iter_mut()
            .find(|entity| entity["key"] == key)
            .unwrap();
        entity[attribute] = json!(value);
    }
    entities.push(
        json!({"key":"ghost","symbol":"ghost","name":"ghost","role":"callable",
        "decls":[{"file":UNUSED,"name":[0,0,0,1]},{"file":UNUSED,"name":[1,0,1,1]}],"src":"scip:fixture"}),
    );
    let relation = |from: &str, to: &str, path: &str, lines: &[u32]| {
        let sites: Vec<Value> = lines
            .iter()
            .map(|&line| json!([path, line, 0, line, 1]))
            .collect();
        let roles: &[&str] = match (from, to) {
            ("a", "b") => &["write", "read"],
            ("b", "a") | ("a", "c2") => &["write"],
            ("b", "c") => &["import"],
            ("a", "ghost") => &["forward-definition"],
            _ => &["read"],
        };
        json!({"from":from,"to":to,"rel":"ref","src":"core:reference-in-body","sites":sites,"roles":roles})
    };
    let mut relations = vec![
        relation("a", "a", A, &[1]),
        relation("a", "b", A, &[2, 3]),
        relation("b", "a", B, &[2]),
        relation("b", "c", B, &[3, 4]),
        relation("a", "c", A, &[4, 5]),
        relation("a", "c2", A, &[6]),
        relation("a", "ghost", A, &[7]),
        relation("c", "t", C, &[2]),
        relation("t", "c", TEST, &[2]),
        relation("r", "c", TEST_RS, &[2]),
        relation("g", "c", TEST_GO, &[2]),
    ];
    if join_cycle {
        relations.push(relation("c", "a", C, &[3]));
    }
    let manifest = json!({
        "format":"gosanja-snapshot","schema":"0.9","tool":{"name":"gosanja","version":tool},
        "project":{"name":"summary-test"},"scopes":[{"path":".","indexers":[],
            "layers":{"base":"present","syntax":syntax,"build":"present","calls":"not-requested"},"builds":[]}],
        "counts":{"files":files.len(),"entities":entities.len(),"relations":relations.len(),
            "externals":0,"targets":targets.len(),"syntax":0,"gaps":gaps.len(),"dropped_local_references":0}
    });
    let mut builder =
        SnapshotBuilder::begin(&serde_json::to_vec(&manifest).unwrap(), Limits::default()).unwrap();
    for (table, rows) in [
        (Table::Files, files),
        (Table::Entities, entities),
        (Table::Externals, vec![]),
        (Table::Targets, targets),
        (Table::Relations, relations),
        (Table::Syntax, vec![]),
        (Table::Gaps, gaps),
    ] {
        let mut body = String::new();
        for row in rows {
            writeln!(body, "{row}").unwrap();
        }
        builder.read_table(table, body.as_bytes()).unwrap();
    }
    builder.finish().unwrap()
}

fn summary<'a>(snapshot: &'a SnapshotModel, test_paths: Option<&[&str]>) -> Summary<'a> {
    let modules = [
        PolicyModule {
            name: "app",
            declaration: "app/",
            files: &[A, B],
        },
        PolicyModule {
            name: "service",
            declaration: "lib/c.rs + other/tests.rs",
            files: &[C, TEST_RS],
        },
    ];
    snapshot
        .summary(SummaryOptions {
            modules: &modules,
            test_files: test_paths.map(|files| PolicyTestFiles {
                rule: "layers",
                pattern: PATTERN,
                files,
            }),
        })
        .unwrap()
}

#[test]
fn references_filter_both_ends_and_keep_scoped_components_and_distinct_dependents() {
    let snapshot = fixture(true, "fixture", "present");
    let summary = summary(&snapshot, Some(&TEST_PATHS));
    let view = summary
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    assert_eq!(
        view.basis(),
        ReferenceBasis::PolicyTestPaths {
            rule: "layers",
            pattern: PATTERN
        }
    );
    assert_eq!(
        view.cycle_counts(),
        CycleCounts {
            participating_files: 4,
            files_in_cycles: 3,
            groups: 1,
            largest: 3
        }
    );
    let groups = view.cycles(PageRequest::default()).unwrap();
    assert_eq!(groups.items[0].files(), [A, B, C]);
    assert_eq!(groups.items[0].directory(), ".");
    let cycle = groups.items[0].view();
    assert_eq!(
        cycle
            .file_dependencies(PageRequest::default())
            .unwrap()
            .total,
        5
    );
    let sites = cycle
        .file_dependency_sites(
            A,
            C,
            PageRequest {
                offset: 1,
                limit: 2,
            },
        )
        .unwrap();
    assert_eq!(
        (sites.total, sites.items.len(), sites.next_offset),
        (3, 2, None)
    );
    assert_eq!(sites.items[1].to, "c2");
    assert!(
        cycle
            .file_dependency_sites(A, UNUSED, PageRequest::default())
            .is_err()
    );
    let app = summary
        .view(Scope::Directory("app"), ReferenceFilter::ExcludeTests)
        .unwrap();
    assert_eq!(app.cycle_counts().files_in_cycles, 2);
    let service = summary
        .view(
            Scope::PolicyModule("service"),
            ReferenceFilter::ExcludeTests,
        )
        .unwrap();
    assert_eq!(
        service.counts(),
        ItemCounts {
            files: 2,
            definitions: 3
        }
    );
    assert_eq!(
        service.file_fan_in(PageRequest::default()).unwrap().items[0].depending_files,
        2
    );
    let module_fan_in = view.module_fan_in(PageRequest::default()).unwrap();
    assert_eq!(module_fan_in.items[0].item, "service");
    assert_eq!(module_fan_in.items[0].depending_files, 2);
    assert!(
        view.file_fan_in(PageRequest {
            offset: 0,
            limit: 0
        })
        .is_err()
    );
    assert!(
        summary
            .view(Scope::Directory("ap"), ReferenceFilter::All)
            .is_err()
    );
}

#[test]
fn policy_can_match_no_paths_without_falling_back_to_snapshot_test_files() {
    let snapshot = fixture(true, "fixture", "present");
    let empty_policy = summary(&snapshot, Some(&[]));
    let view = empty_policy
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    assert!(matches!(
        view.basis(),
        ReferenceBasis::PolicyTestPaths { .. }
    ));
    assert_eq!(view.cycle_counts().files_in_cycles, 4);
    let inherited = summary(&snapshot, None);
    let view = inherited
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    assert_eq!(view.basis(), ReferenceBasis::SnapshotTestFiles);
    assert_eq!(view.cycle_counts().files_in_cycles, 3);
    assert_eq!(view.cycle_counts().participating_files, 6);
}

#[test]
fn gap_rows_are_scoped_by_recorded_place_and_preserve_a_row_multiplicity() {
    let snapshot = fixture(true, "fixture", "present");
    let summary = summary(&snapshot, Some(&TEST_PATHS));
    let view = summary
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    let places = view.gap_places(PageRequest::default()).unwrap();
    assert_eq!(places.total, 3);
    assert_eq!(
        view.gap_kinds()
            .iter()
            .map(|group| group.rows)
            .sum::<usize>(),
        3
    );
    assert_eq!(places.items[0].file, None);
    let app = summary
        .view(Scope::Directory("app"), ReferenceFilter::All)
        .unwrap();
    let rows = app
        .gap_rows(
            Some(GapKind::UnattributedReferences),
            PageRequest::default(),
        )
        .unwrap();
    assert_eq!(rows.total, 1);
    assert_eq!(rows.items[0].row.count, Some(12));
    let module = summary
        .view(Scope::PolicyModule("service"), ReferenceFilter::All)
        .unwrap();
    assert_eq!(
        module.gap_places(PageRequest::default()).unwrap().items[0].file,
        Some(C)
    );
    let cycles = view.cycles(PageRequest::default()).unwrap();
    assert_eq!(
        cycles.items[0]
            .view()
            .gap_rows(None, PageRequest::default())
            .unwrap()
            .total,
        2
    );
}

#[test]
fn gap_files_rank_within_kind_and_open_only_the_selected_observations() {
    let opaque = |file, line| json!({"gap":"opaque-region","file":file,"range":[line,0,line,1],"src":"core:fixture"});
    let snapshot = fixture_with_gaps(
        true,
        "fixture",
        "present",
        vec![
            opaque(C, 4),
            opaque(A, 8),
            opaque(B, 6),
            opaque(A, 3),
            json!({"gap":"document-outside-root","src":"core:fixture"}),
        ],
    );
    let summary = summary(&snapshot, Some(&TEST_PATHS));
    let view = summary.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
    let kinds = view.gap_kinds();
    assert_eq!(kinds.iter().map(|kind| kind.rows).sum::<usize>(), 5);
    for kind in kinds {
        let places = view.gap_files(kind.kind, PageRequest::default()).unwrap();
        assert_eq!(
            places.items.iter().map(|file| file.rows).sum::<usize>(),
            kind.rows
        );
        for file in places.items {
            let evidence = view
                .gap_file_rows(kind.kind, file.file, PageRequest::default())
                .unwrap();
            assert_eq!(evidence.total, file.rows);
            assert!(
                evidence
                    .items
                    .iter()
                    .all(|row| row.file == file.file && row.row.gap == kind.kind)
            );
        }
    }
    let first = view
        .gap_files(
            GapKind::OpaqueRegion,
            PageRequest {
                offset: 0,
                limit: 1,
            },
        )
        .unwrap();
    assert_eq!(first.total, 3);
    assert_eq!(first.next_offset, Some(1));
    assert_eq!(first.items[0].file, Some(A));
    let rest = view
        .gap_files(
            GapKind::OpaqueRegion,
            PageRequest {
                offset: 1,
                limit: 2,
            },
        )
        .unwrap();
    assert_eq!(
        rest.items.iter().map(|row| row.file).collect::<Vec<_>>(),
        [Some(B), Some(C)]
    );
    let selected = view
        .gap_file_rows(GapKind::OpaqueRegion, Some(A), PageRequest::default())
        .unwrap();
    assert_eq!(selected.items[0].row.range.unwrap().start().0, 3);
    assert_eq!(selected.items[1].row.range.unwrap().start().0, 8);
    let app = summary
        .view(Scope::Directory("app"), ReferenceFilter::All)
        .unwrap();
    let outside = app
        .gap_file_rows(GapKind::OpaqueRegion, Some(C), PageRequest::default())
        .unwrap();
    assert_eq!(outside.total, 0);
    assert_eq!(
        app.gap_files(GapKind::OpaqueRegion, PageRequest::default())
            .unwrap()
            .total,
        2
    );
}

#[test]
fn several_declarations_in_one_file_keep_one_identity_and_their_incoming_sites() {
    let snapshot = fixture(false, "fixture", "present");
    let summary = summary(&snapshot, Some(&TEST_PATHS));
    let view = summary
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    let selected = DependencySelection::Definition("ghost");
    assert_eq!(
        view.item_counts(selected).unwrap(),
        ItemCounts {
            files: 1,
            definitions: 1
        }
    );
    let incoming = view
        .dependencies(
            selected,
            Direction::Incoming,
            DependencyGrouping::DependingFile,
        )
        .unwrap();
    assert_eq!(incoming.references, 1);
    let groups = incoming.groups(PageRequest::default()).unwrap();
    assert_eq!(groups.items[0].item, DependencyItem::DependingFile(Some(A)));
}

#[test]
fn selection_counts_and_dependency_groups_keep_the_site_and_target_identity() {
    let snapshot = fixture(true, "fixture", "present");
    let summary = summary(&snapshot, Some(&TEST_PATHS));
    let view = summary
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    assert_eq!(
        view.item_counts(DependencySelection::File(C)).unwrap(),
        ItemCounts {
            files: 1,
            definitions: 2
        }
    );
    let incoming = view
        .dependencies(
            DependencySelection::File(C),
            Direction::Incoming,
            DependencyGrouping::DependingFile,
        )
        .unwrap();
    assert_eq!(incoming.references, 5);
    let sources = incoming.groups(PageRequest::default()).unwrap();
    assert_eq!(
        sources.items[0].item,
        DependencyItem::DependingFile(Some(A))
    );
    assert_eq!(sources.items[0].references, 3);
    assert_eq!(
        sources.items[1].item,
        DependencyItem::DependingFile(Some(B))
    );
    let import = view
        .filtered_dependencies(
            DependencySelection::File(C),
            Direction::Incoming,
            DependencyGrouping::DependingFile,
            &[gosanja_schema::snapshot::RefRole::Import],
        )
        .unwrap();
    assert_eq!(import.references, 2);
    assert_eq!(
        import.groups(PageRequest::default()).unwrap().items[0].item,
        DependencyItem::DependingFile(Some(B))
    );
    let targets = view
        .dependencies(
            DependencySelection::File(A),
            Direction::Outgoing,
            DependencyGrouping::ReferencedDefinition,
        )
        .unwrap();
    let groups = targets.groups(PageRequest::default()).unwrap();
    let c2 = groups
        .items
        .iter()
        .find(|row| row.item == DependencyItem::ReferencedDefinition("c2"))
        .unwrap();
    let evidence = c2.evidence(PageRequest::default()).unwrap();
    assert_eq!(evidence.items[0].from, "a");
    assert_eq!(evidence.items[0].site.unwrap().file(), A);
    let definition = view
        .dependencies(
            DependencySelection::Definition("a"),
            Direction::Outgoing,
            DependencyGrouping::ReferencedDefinition,
        )
        .unwrap();
    let rows = definition.groups(PageRequest::default()).unwrap();
    assert!(
        rows.items
            .iter()
            .any(|row| row.item == DependencyItem::ReferencedDefinition("a"))
    );
    assert!(
        rows.items
            .iter()
            .any(|row| row.item == DependencyItem::UnplacedTarget("ghost"))
    );
}

#[test]
fn cycles_ignore_module_targets_per_site_but_keep_file_evidence() {
    let before = fixture_with_files_and_gaps(
        true,
        "fixture",
        "present",
        &[],
        &[("b", "kind", "go:package")],
        vec![],
        vec![],
    );
    let after = fixture_with_files_and_gaps(
        true,
        "fixture",
        "present",
        &[],
        &[("b", "kind", "rust:module"), ("c", "kind", "rust:module")],
        vec![],
        vec![],
    );
    let previous = summary(&before, Some(&TEST_PATHS));
    let current = summary(&after, Some(&TEST_PATHS));
    let old = previous
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    let now = current
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    let page = PageRequest::default();
    let prior = old.cycles(page).unwrap().items.remove(0);
    assert_eq!(prior.files(), [A, B, C]);
    assert!(now.cycle_by_id(&prior.id()).is_none());
    let cycle = now.cycles(page).unwrap().items.remove(0);
    assert_eq!(cycle.files(), [A, C]);
    assert_eq!(now.file_dependency_sites(A, B, page).unwrap().total, 2);
    assert_eq!(
        cycle
            .view()
            .file_dependency_sites(A, C, page)
            .unwrap()
            .total,
        3
    );
    assert_eq!(old.cycle_excluded_kinds(), &[] as &[&str]);
    assert_eq!(now.cycle_excluded_kinds(), ["rust:module"]);
    assert!(now.cycle_splits().is_none());
    let splits = cycle.view().cycle_splits().unwrap();
    assert_eq!(
        splits
            .iter()
            .map(|s| (s.from, s.to, s.references, s.lost_pairs))
            .collect::<Vec<_>>(),
        [(A, C, 1, 1), (C, A, 1, 1)]
    );
    let change = old.compare(&now);
    assert_eq!(change.cycles.previous.files_in_cycles, 3);
    assert_eq!(change.cycles.current.files_in_cycles, 2);
    assert_eq!(change.cycle_files.unwrap().removed, [B]);
}

#[test]
fn cycle_counts_and_the_selected_map_leave_out_tests_inside_production_files() {
    let snapshot = fixture_with_files_and_gaps(
        true,
        "fixture",
        "present",
        &[],
        &[("b", "test", "cfg"), ("c2", "test", "cfg")],
        vec![],
        vec![],
    );
    let inherited = summary(&snapshot, None);
    let hidden = inherited
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    let cycle = hidden
        .cycles(PageRequest::default())
        .unwrap()
        .items
        .remove(0);
    assert_eq!(cycle.files(), [A, C]);
    let selected = cycle.view();
    let map = selected.filtered_map(MapQuery {
        grouping: MapGrouping::Files,
        ..MapQuery::default()
    });
    let count = map
        .dependencies
        .iter()
        .find(|d| d.from == MapItemId::File(A))
        .unwrap()
        .references();
    assert_eq!(count, 2);
    assert_eq!(selected.cycle_splits().unwrap()[1].references, count);
    assert_eq!(
        inherited
            .view(Scope::Snapshot, ReferenceFilter::All)
            .unwrap()
            .cycle_counts()
            .files_in_cycles,
        4
    );
    // An explicit path rule supplies its own complete classification.
    let policy = summary(&snapshot, Some(&TEST_PATHS));
    assert_eq!(
        policy
            .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
            .unwrap()
            .cycle_counts()
            .files_in_cycles,
        3
    );
}

#[test]
fn splits_with_the_same_pair_loss_show_fewer_sites_first() {
    let snapshot = fixture(true, "fixture", "present");
    let summary = summary(&snapshot, Some(&TEST_PATHS));
    let view = summary
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    let cycle = view.cycles(PageRequest::default()).unwrap().items.remove(0);
    let splits = cycle.view().cycle_splits().unwrap();
    assert_eq!(
        splits
            .iter()
            .map(|row| (row.from, row.to, row.references, row.lost_pairs))
            .collect::<Vec<_>>(),
        [(C, A, 1, 2), (A, B, 2, 2)]
    );
}

#[test]
fn comparison_applies_compatibility_to_the_figures_that_use_the_changed_layer() {
    let one = fixture(false, "fixture", "present");
    let two = fixture(true, "fixture", "not-requested");
    let older = summary(&one, Some(&TEST_PATHS));
    let newer = summary(&two, Some(&TEST_PATHS));
    let prior = older
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    let now = newer
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    let comparison = prior.compare(&now);
    assert_eq!(comparison.cycles.previous.files_in_cycles, 2);
    assert_eq!(comparison.cycles.current.files_in_cycles, 3);
    assert!(comparison.cycle_files.is_none());
    assert!(!comparison.cycles.comparable());
    assert!(comparison.directory_directions.changes.is_none());
    assert!(comparison.module_directions.changes.is_none());
    assert!(comparison.file_fan_in_growth.is_none());
    assert_eq!(comparison.gaps.previous, 3);
    assert_eq!(comparison.gaps.current, 3);
    assert!(matches!(
        &comparison.gaps.issues[..],
        [ComparisonIssue::Layer {
            layer: Layer::Syntax,
            previous: LayerState::Present,
            current: LayerState::NotRequested,
            ..
        }]
    ));
    let all = newer.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
    assert!(
        prior
            .compare(&all)
            .cycles
            .issues
            .contains(&ComparisonIssue::ReferenceBasis)
    );
    let other = fixture(true, "other tool", "present");
    let other_summary = summary(&other, Some(&TEST_PATHS));
    let newer_tool = other_summary
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    assert_eq!(
        prior.compare(&newer_tool).files.issues,
        [ComparisonIssue::Tool]
    );
    assert_eq!(prior.compare(&prior).cycle_files.unwrap().added.len(), 0);
}

const POLICY_SITES: [PolicySite<'static>; 1] = [PolicySite { file: A, line: 5 }];
const POLICY_RULE: PolicyRule<'static> = PolicyRule {
    policy_id: "same-policy",
    name: "layers",
    kind: PolicyRuleKind::AllowedDependencies,
    status: PolicyStatus::Violation,
    held: true,
    groups: &[GroupMembership {
        name: "service",
        files: &[C, TEST_RS],
        complete: true,
    }],
    unassigned_files: &[A, B],
    declarations: &[
        DeclaredDirection {
            from: "app",
            to: "service",
            permission: PermissionScope::Test,
            references: 3,
            unresolved_references: 0,
            evidence_held: false,
        },
        DeclaredDirection {
            from: "service",
            to: "app",
            permission: PermissionScope::All,
            references: 0,
            unresolved_references: 2,
            evidence_held: true,
        },
    ],
    observations: &[
        ObservedDirection {
            from: "app",
            to: "service",
            scope: EvidenceScope::Production,
            kind: ObservationKind::Placed,
            references: 2,
            declared: false,
            evidence_held: false,
        },
        ObservedDirection {
            from: "app",
            to: "service",
            scope: EvidenceScope::Test,
            kind: ObservationKind::Placed,
            references: 3,
            declared: true,
            evidence_held: false,
        },
        ObservedDirection {
            from: "service",
            to: "app",
            scope: EvidenceScope::Production,
            kind: ObservationKind::UnresolvedExternal,
            references: 2,
            declared: true,
            evidence_held: true,
        },
    ],
    violations: &[PolicyViolation {
        kind: ViolationKind::ForbiddenDependency,
        members: &[],
        direction: ViolationDirection {
            from: "app",
            to: "service",
            scope: EvidenceScope::Production,
            sites: &POLICY_SITES,
            remaining_sites: 1,
        },
        cycle: &[],
        remaining_cycle_edges: 0,
    }],
};

#[test]
fn first_policy_findings_use_the_whole_rule_and_respect_the_view_scope() {
    let snapshot = fixture(true, "fixture", "present");
    let summary = summary(&snapshot, Some(&TEST_PATHS));
    let root = summary.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
    let directory = summary
        .view(Scope::Directory("lib"), ReferenceFilter::All)
        .unwrap();
    let rule = POLICY_RULE;
    let whole = root.policy(rule);
    let first = whole.first_findings();
    assert_eq!(first.violation, Some(rule.violations[0]));
    assert_eq!(first.unassigned_file, Some(A));
    assert_eq!(first.held, Some(("service", "app")));
    assert_eq!(first.undeclared, Some(("app", "service")));
    let held_observation = PolicyRule {
        declarations: &[],
        ..rule
    };
    assert_eq!(
        root.policy(held_observation).first_findings().held,
        Some(("service", "app"))
    );
    assert_eq!(
        directory.policy(rule).first_findings(),
        PolicyFindings {
            violation: None,
            unassigned_file: None,
            held: None,
            undeclared: None,
        }
    );
}

#[test]
fn a_refused_cycle_belongs_to_each_member_and_stays_the_same_on_another_way_around() {
    let snapshot = fixture(true, "fixture", "present");
    let summary = summary(&snapshot, Some(&TEST_PATHS));
    let root = summary.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
    let module = summary
        .view(Scope::PolicyModule("service"), ReferenceFilter::All)
        .unwrap();
    let between = |from, to| ViolationDirection {
        from,
        to,
        scope: EvidenceScope::All,
        ..POLICY_RULE.violations[0].direction
    };
    let cycle = |members, from, to| {
        [PolicyViolation {
            kind: ViolationKind::Cycle,
            members,
            direction: between(from, to),
            ..POLICY_RULE.violations[0]
        }]
    };
    let rule = |violations| PolicyRule {
        kind: PolicyRuleKind::NoCycles,
        held: false,
        declarations: &[],
        violations,
        ..POLICY_RULE
    };
    let members = &["app", "render", "service"][..];
    let shown = cycle(members, "app", "render");
    let page = PageRequest::default();
    let of_module = module.policy(rule(&shown)).violations(page);
    assert_eq!(of_module.unwrap().unwrap().total, 1);

    let same = cycle(members, "render", "service");
    let smaller = cycle(&members[..2], "app", "render");
    for (later, changed) in [(&same, 0), (&smaller, 1)] {
        let comparison = root.compare_policy(&root, rule(&shown), rule(later));
        let changes = comparison.reported_violations.unwrap();
        assert_eq!(
            (changes.added.len(), changes.removed.len()),
            (changed, changed)
        );
    }
}

#[test]
fn report_queries_preserve_permissions_uncovered_observations_holds_and_sites() {
    let snapshot = fixture(true, "fixture", "present");
    let summary = summary(&snapshot, Some(&TEST_PATHS));
    let root = summary.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
    let module = summary
        .view(Scope::PolicyModule("service"), ReferenceFilter::All)
        .unwrap();
    let directory = summary
        .view(Scope::Directory("lib"), ReferenceFilter::All)
        .unwrap();
    let rule = POLICY_RULE;
    let page = PageRequest::default();
    let whole = root.policy(rule);
    assert_eq!(whole.scope, PolicyScope::WholeRule);
    assert_eq!(whole.status, PolicyStatus::Violation);
    assert!(whole.held);
    let declarations = whole.declarations(page).unwrap().unwrap();
    assert_eq!(declarations.items[0].permission, PermissionScope::Test);
    assert_eq!(declarations.items[1].references, 0);
    assert!(declarations.items[1].evidence_held);
    assert_eq!(declarations.items[1].unresolved_references, 2);
    let uncovered = whole.observations(true, page).unwrap().unwrap();
    assert_eq!(uncovered.items.len(), 1);
    assert_eq!(uncovered.items[0].scope, EvidenceScope::Production);
    assert_eq!(uncovered.items[0].references, 2);
    assert_eq!(
        whole.observations(false, page).unwrap().unwrap().items[2].kind,
        ObservationKind::UnresolvedExternal
    );
    let one = PageRequest {
        offset: 1,
        limit: 1,
    };
    let unassigned = whole.unassigned_files(one).unwrap().unwrap();
    assert_eq!((unassigned.items, unassigned.total), (vec![B], 2));
    let group = module.policy(rule).unassigned_files(page).unwrap().unwrap();
    assert_eq!(group.items, [A, B]);
    assert!(
        directory
            .policy(rule)
            .unassigned_files(page)
            .unwrap()
            .is_none()
    );
    let violations = whole.violations(page).unwrap().unwrap();
    assert_eq!(violations.items[0].direction.sites, &POLICY_SITES);
    assert_eq!(violations.items[0].direction.remaining_sites, 1);
    assert_eq!(
        module.policy(rule).scope,
        PolicyScope::IncidentGroup("service")
    );
    assert!(
        directory
            .policy(rule)
            .observations(false, page)
            .unwrap()
            .is_none()
    );
    let previous = PolicyRule {
        violations: &[],
        status: PolicyStatus::NoObservedViolations,
        held: false,
        ..rule
    };
    let current = PolicyRule {
        held: false,
        ..rule
    };
    let comparison = root.compare_policy(&root, previous, current);
    assert_eq!(
        comparison.reported_violations.unwrap().added[0]
            .direction
            .sites,
        &POLICY_SITES
    );
    assert!(
        root.compare_policy(&root, previous, rule)
            .issues
            .contains(&ComparisonIssue::PolicyCoverage)
    );
}

#[test]
fn undeclared_policy_pairs_fold_placed_test_and_production_rows() {
    let snapshot = fixture(true, "fixture", "present");
    let summary = summary(&snapshot, Some(&TEST_PATHS));
    let root = summary.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
    let observations = [
        POLICY_RULE.observations[0],
        ObservedDirection {
            declared: false,
            ..POLICY_RULE.observations[1]
        },
        ObservedDirection {
            declared: false,
            ..POLICY_RULE.observations[2]
        },
    ];
    let rule = PolicyRule {
        observations: &observations,
        ..POLICY_RULE
    };
    let counts = root.policy(rule).undeclared_directions().unwrap();
    assert_eq!((counts.pairs, counts.observation_rows), (1, 2));
    let folder = summary
        .view(Scope::Directory("lib"), ReferenceFilter::All)
        .unwrap();
    assert!(folder.policy(rule).undeclared_directions().is_none());
}

#[test]
fn map_sites_and_hidden_counts_follow_the_same_ordered_filter() {
    use gosanja_schema::snapshot::RefRole;
    use gosanja_viewer_model::structure::summary::{
        FilterHidden, MapFilter, MapGrouping, MapItemId, MapQuery,
    };

    let snapshot = fixture(true, "fixture", "present");
    let summary = summary(&snapshot, Some(&TEST_PATHS));
    let root = summary
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    let map = root.filtered_map(MapQuery {
        grouping: MapGrouping::Files,
        filter: MapFilter {
            roles: &[RefRole::Read, RefRole::Write],
            minimum_references: 2,
        },
        ..MapQuery::default()
    });
    assert_eq!(
        map.hidden.tests,
        FilterHidden {
            files: 3,
            dependencies: 4
        }
    );
    assert_eq!(
        map.hidden.roles,
        FilterHidden {
            files: 0,
            dependencies: 2
        }
    );
    assert_eq!(
        map.hidden.minimum_references,
        FilterHidden {
            files: 0,
            dependencies: 2
        }
    );
    assert_eq!(map.items.len(), 4);
    assert!(
        map.items
            .iter()
            .any(|item| item.id == MapItemId::File(UNUSED))
    );
    assert_eq!(map.dependencies.len(), 2);
    let edge = map
        .dependencies
        .iter()
        .find(|edge| edge.to == MapItemId::File(B))
        .unwrap();
    assert_eq!(edge.references(), 2);
    let evidence = edge
        .evidence(PageRequest {
            offset: 0,
            limit: 1,
        })
        .unwrap();
    assert_eq!(evidence.total, edge.references());
    assert_eq!(evidence.next_offset, Some(1));
    assert_eq!(evidence.items[0].roles.unwrap().len(), 2);

    let grouped_evidence = edge.grouped(DependencyGrouping::DependingFile);
    assert_eq!(grouped_evidence.references, edge.references());
    let sources = grouped_evidence.groups(PageRequest::default()).unwrap();
    let counts = sources.items[0].role_counts();
    assert_eq!(
        counts
            .iter()
            .map(|row| (row.role, row.references))
            .collect::<Vec<_>>(),
        [(Some(RefRole::Write), 2), (Some(RefRole::Read), 2)]
    );
    assert_eq!(
        sources.items[0]
            .evidence(PageRequest::default())
            .unwrap()
            .total,
        2
    );

    let grouped = root.filtered_map(MapQuery {
        filter: MapFilter {
            roles: &[RefRole::Read, RefRole::Write, RefRole::Import],
            minimum_references: 4,
        },
        ..MapQuery::default()
    });
    assert_eq!(grouped.dependencies.len(), 1);
    let direction = &grouped.dependencies[0];
    assert_eq!(direction.from, MapItemId::Directory("app"));
    assert_eq!(direction.to, MapItemId::Directory("lib"));
    assert_eq!(direction.references(), 5);
    let policy = root.filtered_map(MapQuery {
        grouping: MapGrouping::PolicyModules,
        ..MapQuery::default()
    });
    assert!(
        policy
            .items
            .iter()
            .any(|item| item.id == MapItemId::PolicyModule("service"))
    );
}

#[test]
fn lone_containers_follow_the_shown_files_down_to_the_first_choice() {
    let snapshot = fixture(true, "fixture", "present");
    let hidden = [C, TEST_RS, TEST_GO, UNUSED, A, B];
    let only_nested = summary(&snapshot, Some(&hidden));
    let lib = MapItemId::Directory("lib");
    let tests = MapItemId::Directory("lib/tests");
    let containers = |summary: &Summary<'_>, scope, filter, grouping| {
        let view = summary.view(scope, filter).unwrap();
        let open = view.lone_containers(grouping);
        let map = view.filtered_map(MapQuery {
            grouping,
            expanded: &open,
            ..MapQuery::default()
        });
        assert!(
            map.items
                .iter()
                .filter(|item| open.contains(&item.id))
                .all(|item| item.expanded)
        );
        format!("{open:?}")
    };
    let children = MapGrouping::Children;
    let without = ReferenceFilter::ExcludeTests;
    assert_eq!(
        containers(&only_nested, Scope::Snapshot, without, children),
        format!("{:?}", [lib, tests])
    );
    assert_eq!(
        containers(&only_nested, Scope::Directory("lib"), without, children),
        format!("{:?}", [tests])
    );
    assert_eq!(
        containers(
            &only_nested,
            Scope::Snapshot,
            ReferenceFilter::All,
            children
        ),
        "[]",
        "hidden files count once they are shown"
    );
    assert_eq!(
        containers(&only_nested, Scope::Snapshot, without, MapGrouping::Files),
        "[]"
    );

    let library = [PolicyModule {
        name: "library",
        declaration: "lib/",
        files: &[C, TEST, UNUSED],
    }];
    let grouped = snapshot
        .summary(SummaryOptions {
            modules: &library,
            test_files: Some(PolicyTestFiles {
                rule: "layers",
                pattern: PATTERN,
                files: &hidden,
            }),
        })
        .unwrap();
    assert_eq!(
        containers(
            &grouped,
            Scope::Snapshot,
            without,
            MapGrouping::PolicyModules
        ),
        format!(
            "{:?}",
            [
                MapItemId::PolicyModule("library"),
                MapItemId::ModuleDirectory {
                    module: "library",
                    path: "lib/tests"
                }
            ]
        )
    );
}

#[test]
fn a_folder_that_could_not_be_indexed_still_opens_onto_the_files_inside_it() {
    let tables = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/multi-language/expected-partial");
    let load = |folder: &str, file: &str, missing: Option<&str>| {
        let read = |name| {
            let mut text = std::fs::read_to_string(tables.join(name)).unwrap();
            let id = format!("go@{folder}");
            for (old, new) in [
                ("nested/main.go", file),
                ("\"path\":\"nested\"", &format!("\"path\":\"{folder}\"")),
                ("scope:9:go@nested", &format!("scope:{}:{id}", id.len())),
                ("@nested", &format!("@{folder}")),
            ] {
                text = text.replace(old, new);
            }
            text
        };
        let mut manifest: Value = serde_json::from_str(&read("manifest.json")).unwrap();
        let mut gaps = read("gaps.jsonl");
        if let Some(path) = missing {
            let scopes = manifest["scopes"].as_array_mut().unwrap();
            let mut scope = scopes.last().unwrap().clone();
            let id = format!("typescript@{path}");
            let known = scope["id"].as_str().unwrap();
            let rows = gaps.lines().filter(|row| row.contains(known));
            let rows: String = rows.map(|row| row.replace(known, &id) + "\n").collect();
            gaps += &rows;
            scope["id"] = json!(id);
            scope["path"] = json!(path);
            scopes.push(scope);
            let count = gaps.lines().count();
            manifest["counts"]["gaps"] = json!(count);
        }
        let manifest = serde_json::to_vec(&manifest).unwrap();
        let mut builder = SnapshotBuilder::begin(&manifest, Limits::default()).unwrap();
        for table in Table::ALL {
            let rows = match table {
                Table::Gaps => gaps.clone(),
                _ => read(table.file_name()),
            };
            builder.read_table(table, rows.as_bytes()).unwrap();
        }
        builder.finish().unwrap()
    };
    let opened = |snapshot: &SnapshotModel, hidden: &[&str]| {
        let summary = snapshot
            .summary(SummaryOptions {
                modules: &[],
                test_files: Some(PolicyTestFiles {
                    rule: "layers",
                    pattern: PATTERN,
                    files: hidden,
                }),
            })
            .unwrap();
        let view = summary
            .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
            .unwrap();
        let open = view.lone_containers(MapGrouping::Children);
        let map = view.filtered_map(MapQuery {
            expanded: &open,
            ..MapQuery::default()
        });
        assert!(
            map.items
                .iter()
                .all(|item| item.expanded == open.contains(&item.id)),
            "{:?}",
            map.items
        );
        format!("{open:?}")
    };
    let folders = |paths: &[&'static str]| {
        let folders: Vec<_> = paths.iter().copied().map(MapItemId::Directory).collect();
        format!("{folders:?}")
    };
    let rust = ["src/lib.rs", "src/views.rs"];
    let inside = "packages/app/cmd/main.go";
    let holds_files = load("packages/app", inside, None);
    assert_eq!(
        opened(&holds_files, &rust),
        folders(&["packages", "packages/app", "packages/app/cmd"])
    );
    assert_eq!(
        opened(&holds_files, &[rust[0], rust[1], inside]),
        folders(&["packages"]),
        "with nothing else inside, the folder itself is the first item to choose"
    );
    let nested = load("packages/app", inside, Some("packages/app/web/client"));
    assert_eq!(
        opened(&nested, &[rust[0], rust[1], inside]),
        folders(&["packages", "packages/app", "packages/app/web"])
    );
}

#[test]
fn filtered_fan_in_counts_only_files_that_use_a_selected_role() {
    use gosanja_schema::snapshot::RefRole;

    let snapshot = fixture(true, "fixture", "present");
    let summary = summary(&snapshot, Some(&TEST_PATHS));
    let ranked = |filter, roles: &[RefRole]| {
        let view = summary.view(Scope::Snapshot, filter).unwrap();
        view.filtered_file_fan_in(roles, PageRequest::default())
            .unwrap()
            .items
            .iter()
            .map(|row| (row.item, row.depending_files))
            .collect::<Vec<_>>()
    };
    let all = ReferenceFilter::All;
    assert_eq!(ranked(all, &[])[0], (C, 5));
    assert_eq!(ranked(all, &[RefRole::Read])[0], (C, 4));
    assert_eq!(ranked(all, &[RefRole::Import]), [(C, 1)]);
    assert_eq!(
        ranked(ReferenceFilter::ExcludeTests, &[RefRole::Read])[0],
        (A, 1)
    );
}

/// A part, the references it exchanges and the definitions behind them.
type PartRow = (String, usize, Vec<(String, usize)>);

fn part_row(part: MapItemId<'_>, names: &[(&str, usize)]) -> PartRow {
    let counted = names.iter().map(|&(key, count)| (key.to_owned(), count));
    let references = names.iter().map(|(_, count)| count).sum();
    (format!("{part:?}"), references, counted.collect())
}

fn part_rows(
    view: &SummaryView<'_, '_>,
    selection: DependencySelection<'_>,
    direction: Direction,
    roles: &[gosanja_schema::snapshot::RefRole],
) -> Vec<PartRow> {
    let rows = view.part_relations(selection, direction, roles).unwrap();
    rows.into_iter()
        .map(|row| {
            let names = row.definitions.iter();
            let names = names.map(|&(key, count)| (key.to_owned(), count));
            (format!("{:?}", row.part), row.references, names.collect())
        })
        .collect()
}

#[test]
fn neighbouring_parts_are_modules_then_folders_and_break_down_inside_the_same_module() {
    use gosanja_schema::snapshot::RefRole;

    let file = DependencySelection::File;
    let scope = DependencySelection::Scope;
    let (incoming, outgoing) = (Direction::Incoming, Direction::Outgoing);
    let (module, folder) = (MapItemId::PolicyModule, MapItemId::Directory);

    let snapshot = fixture(false, "fixture", "present");
    let layered = summary(&snapshot, Some(&TEST_PATHS));
    let all = layered.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
    assert_eq!(all.home(scope), Ok(None));
    assert_eq!(all.home(file(A)), Ok(Some(module("app"))));
    assert_eq!(all.home(file(TEST)), Ok(Some(folder("lib/tests"))));
    assert_eq!(all.home(file("absent.rs")), Err(SummaryError::UnknownScope));
    assert_eq!(
        part_rows(&all, file(A), outgoing, &[]),
        [
            part_row(module("service"), &[("c", 2), ("c2", 1)]),
            part_row(MapItemId::File(B), &[("b", 2)]),
        ]
    );
    assert_eq!(
        part_rows(&all, file(A), outgoing, &[RefRole::Write]),
        [
            part_row(module("service"), &[("c2", 1)]),
            part_row(MapItemId::File(B), &[("b", 2)]),
        ],
        "other parts come before the files around the selection"
    );

    let service = layered
        .view(Scope::PolicyModule("service"), ReferenceFilter::All)
        .unwrap();
    assert_eq!(service.home(scope), Ok(Some(module("service"))));
    assert_eq!(
        part_rows(&service, scope, incoming, &[]),
        [
            part_row(module("app"), &[("c", 4), ("c2", 1)]),
            part_row(folder("lib/tests"), &[("c", 1)]),
            part_row(folder("other"), &[("c", 1)]),
        ]
    );
    let shown = layered
        .view(
            Scope::PolicyModule("service"),
            ReferenceFilter::ExcludeTests,
        )
        .unwrap();
    assert_eq!(part_rows(&shown, scope, incoming, &[]).len(), 1);
    assert_eq!(part_rows(&shown, scope, outgoing, &[]), []);

    let lib = layered
        .view(Scope::Directory("lib"), ReferenceFilter::All)
        .unwrap();
    assert_eq!(lib.home(scope), Ok(Some(folder("lib"))));
    assert_eq!(
        part_rows(&lib, scope, incoming, &[])[1].0,
        format!("{:?}", folder("other"))
    );
    assert_eq!(
        part_rows(&lib, scope, incoming, &[])[2].0,
        format!("{:?}", module("service"))
    );
}

#[test]
fn a_part_is_the_module_that_alone_owns_every_selected_file() {
    let snapshot = fixture(false, "fixture", "present");
    let scope = DependencySelection::Scope;
    let shared = PolicyModule {
        name: "service",
        declaration: "everything",
        files: &[A, B, C],
    };
    let wide = snapshot
        .summary(SummaryOptions {
            modules: &[shared],
            test_files: None,
        })
        .unwrap();
    let app = wide
        .view(Scope::Directory("app"), ReferenceFilter::All)
        .unwrap();
    assert_eq!(
        app.home(scope),
        Ok(Some(MapItemId::PolicyModule("service")))
    );
    assert_eq!(
        part_rows(&app, scope, Direction::Outgoing, &[])[0].0,
        format!("{:?}", MapItemId::Directory("lib"))
    );

    let twice = PolicyModule {
        name: "app",
        ..shared
    };
    let unclear = snapshot
        .summary(SummaryOptions {
            modules: &[shared, twice],
            test_files: None,
        })
        .unwrap();
    let view = unclear.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
    assert_eq!(
        view.home(DependencySelection::File(C)),
        Ok(Some(MapItemId::Directory("lib")))
    );
}

#[test]
fn a_folder_that_the_module_shares_with_unowned_files_is_one_part() {
    let snapshot = fixture(false, "fixture", "present");
    let owner = PolicyModule {
        name: "service",
        declaration: "lib/ + other/tests.rs",
        files: &[C, TEST, UNUSED, TEST_RS],
    };
    let summary = snapshot
        .summary(SummaryOptions {
            modules: &[owner],
            test_files: None,
        })
        .unwrap();
    let lib = summary
        .view(Scope::Directory("lib"), ReferenceFilter::All)
        .unwrap();
    let (scope, incoming) = (DependencySelection::Scope, Direction::Incoming);
    assert_eq!(
        lib.home(scope),
        Ok(Some(MapItemId::PolicyModule("service")))
    );
    let other = MapItemId::Directory("other");
    assert_eq!(
        part_rows(&lib, scope, incoming, &[]),
        [
            part_row(MapItemId::Directory("app"), &[("c", 4), ("c2", 1)]),
            part_row(other, &[("c", 2)]),
        ]
    );
    let grouping = DependencyGrouping::ReferencedDefinition;
    let opened = lib.part_dependencies(scope, incoming, other, grouping, &[]);
    assert_eq!(opened.unwrap().references, 2);
}

#[test]
fn one_neighbouring_part_opens_exactly_the_references_it_counts() {
    let snapshot = fixture(false, "fixture", "present");
    let summary = summary(&snapshot, Some(&TEST_PATHS));
    let view = summary.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
    for direction in [Direction::Incoming, Direction::Outgoing] {
        for path in [A, B, C] {
            let selection = DependencySelection::File(path);
            let parts = view.part_relations(selection, direction, &[]).unwrap();
            let mut references = 0;
            for row in &parts {
                let opened = view
                    .part_dependencies(
                        selection,
                        direction,
                        row.part,
                        DependencyGrouping::ReferencedDefinition,
                        &[],
                    )
                    .unwrap();
                assert_eq!(opened.references, row.references);
                let groups = opened.groups(PageRequest::default()).unwrap();
                assert_eq!(groups.total, row.definitions.len());
                references += row.references;
            }
            let grouping = DependencyGrouping::DependingFile;
            let whole = view.dependencies(selection, direction, grouping).unwrap();
            assert_eq!(references, whole.references);
        }
    }
}

#[test]
fn cycle_identifier_reopens_the_same_membership_after_a_new_load() {
    let first = fixture(true, "fixture", "present");
    let second = fixture(true, "fixture", "present");
    let earlier = fixture(false, "fixture", "present");
    let one = summary(&first, Some(&TEST_PATHS));
    let two = summary(&second, Some(&TEST_PATHS));
    let three = summary(&earlier, Some(&TEST_PATHS));
    let view = one
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    let cycles = view.cycles(PageRequest::default()).unwrap();
    let id = cycles.items[0].id();
    assert_eq!(id.strip_prefix("cycle-").unwrap().len(), 64);
    let same = two
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    assert_eq!(same.cycle_by_id(&id).unwrap().files(), [A, B, C]);
    let different = three
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    assert!(different.cycle_by_id(&id).is_none());
    let nested = one
        .view(Scope::Directory("app"), ReferenceFilter::ExcludeTests)
        .unwrap();
    assert!(nested.cycle_by_id(&id).is_none());
}

#[test]
fn expanded_map_filters_actual_arrows() {
    use gosanja_schema::snapshot::RefRole;
    use gosanja_viewer_model::structure::summary::{MapFilter, MapItemId, MapQuery};

    let snapshot = fixture(true, "fixture", "present");
    let summary = summary(&snapshot, Some(&TEST_PATHS));
    let root = summary
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    let app = MapItemId::Directory("app");
    let library = MapItemId::Directory("lib");
    let filter = MapFilter {
        roles: &[RefRole::Read, RefRole::Write, RefRole::Import],
        minimum_references: 0,
    };

    let collapsed = root.filtered_map(MapQuery {
        filter,
        ..MapQuery::default()
    });
    let collapsed_arrow = collapsed
        .dependencies
        .iter()
        .find(|edge| edge.from == app && edge.to == library)
        .unwrap();
    let children = root.filtered_map(MapQuery {
        expanded: &[app],
        filter,
        ..MapQuery::default()
    });
    let outward: Vec<_> = children
        .dependencies
        .iter()
        .filter(|edge| edge.to == library)
        .collect();
    assert_eq!(
        outward
            .iter()
            .map(|edge| edge.references())
            .collect::<Vec<_>>(),
        [3, 2]
    );
    assert_eq!(
        outward.iter().map(|edge| edge.references()).sum::<usize>(),
        collapsed_arrow.references()
    );
    let child = children
        .items
        .iter()
        .find(|item| item.id == MapItemId::File(A))
        .unwrap();
    assert_eq!(child.parent, Some(app));
    assert!(
        children
            .items
            .iter()
            .any(|item| item.id == app && item.expanded)
    );
    assert!(
        children
            .dependencies
            .iter()
            .any(|edge| edge.from == MapItemId::File(A) && edge.to == MapItemId::File(B))
    );

    let minimum = MapFilter {
        minimum_references: 4,
        ..filter
    };
    let collapsed_above_minimum = root.filtered_map(MapQuery {
        filter: minimum,
        ..MapQuery::default()
    });
    assert!(
        collapsed_above_minimum
            .dependencies
            .iter()
            .any(|edge| edge.from == app && edge.to == library)
    );
    let expanded_below_minimum = root.filtered_map(MapQuery {
        expanded: &[app],
        filter: minimum,
        ..MapQuery::default()
    });
    assert_eq!(expanded_below_minimum.dependencies.len(), 0);
    assert_eq!(
        expanded_below_minimum
            .hidden
            .minimum_references
            .dependencies,
        5
    );
}

#[test]
fn expanded_map_keeps_unplaced_targets_on_the_original_aggregate() {
    use gosanja_viewer_model::structure::summary::{MapItemId, MapQuery};

    let snapshot = fixture(true, "fixture", "present");
    let summary = summary(&snapshot, Some(&TEST_PATHS));
    let root = summary
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    let app = MapItemId::Directory("app");
    let library = MapItemId::Directory("lib");
    let collapsed = root.filtered_map(MapQuery::default());
    let original = collapsed
        .dependencies
        .iter()
        .find(|edge| edge.from == app && edge.to == library)
        .unwrap();
    let expanded = root.filtered_map(MapQuery {
        expanded: &[library],
        ..MapQuery::default()
    });
    let placed = expanded
        .dependencies
        .iter()
        .find(|edge| edge.from == app && edge.to == MapItemId::File(C))
        .unwrap();
    let residual = expanded
        .dependencies
        .iter()
        .find(|edge| edge.from == app && edge.to == library)
        .unwrap();
    assert_eq!(
        (
            original.references(),
            placed.references(),
            residual.references()
        ),
        (6, 5, 1)
    );
    let page = PageRequest::default();
    let mut expanded_sites = placed.evidence(page).unwrap().items;
    let mut residual_sites = residual.evidence(page).unwrap().items;
    assert!(residual_sites[0].site.target.is_none());
    expanded_sites.append(&mut residual_sites);
    expanded_sites.sort();
    assert_eq!(original.evidence(page).unwrap().items, expanded_sites);
    let grouped = residual.grouped(DependencyGrouping::ReferencedDefinition);
    let items = grouped.groups(page).unwrap();
    assert_eq!(items.items[0].item, DependencyItem::UnplacedTarget("ghost"));
    assert_eq!(
        (grouped.unplaced_targets, items.items[0].unplaced_targets),
        (1, 1)
    );
}

#[test]
fn pair_keeps_a_recorded_direction_filtered_to_zero_and_uses_either_side_for_minimum() {
    use gosanja_schema::snapshot::RefRole;
    use gosanja_viewer_model::structure::summary::{
        MapChange, MapFilter, MapGrouping, MapItemId, MapObservation, MapQuery,
    };

    let snapshot = fixture(false, "fixture", "present");
    let previous = summary(&snapshot, Some(&[B]));
    let current = summary(&snapshot, Some(&[]));
    let [old, new] = [&previous, &current].map(|summary| {
        summary
            .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
            .unwrap()
    });
    let mut query = MapQuery {
        grouping: MapGrouping::Files,
        filter: MapFilter {
            roles: &[RefRole::Write],
            minimum_references: 2,
        },
        ..MapQuery::default()
    };
    let key = (MapItemId::File(A), MapItemId::File(B));
    let pair = old.compare_map(&new, query);
    let direction = pair
        .directions
        .iter()
        .find(|edge| (edge.from, edge.to) == key)
        .unwrap();
    assert_eq!(direction.change, Some(MapChange::Changed));
    assert!(matches!(&direction.previous, MapObservation::Value(edge) if edge.references() == 0));
    let MapObservation::Value(current) = &direction.current else {
        panic!("current direction is recorded")
    };
    assert_eq!(current.references(), 2);
    assert_eq!(
        current
            .evidence(PageRequest {
                offset: 1,
                limit: 1
            })
            .unwrap()
            .total,
        2
    );

    let removed = old.compare_map_changes(&new, query, &[MapChange::Removed]);
    assert!(
        removed
            .directions
            .iter()
            .all(|edge| (edge.from, edge.to) != key)
    );
    assert_eq!(removed.hidden, pair.hidden);
    assert!(removed.hidden_change_directions > 0);

    query.filter.minimum_references = 3;
    let pair = old.compare_map(&new, query);
    assert!(
        pair.directions
            .iter()
            .all(|edge| (edge.from, edge.to) != key)
    );
    assert_eq!(pair.hidden.minimum_references.dependencies, 3);
}

#[test]
fn pair_does_not_compare_directions_from_different_syntax_layers() {
    use gosanja_viewer_model::structure::summary::MapObservation;

    let [before, after] =
        ["not-requested", "present"].map(|syntax| fixture(false, "fixture", syntax));
    let [before, after] =
        [&before, &after].map(|snapshot| snapshot.summary(SummaryOptions::default()).unwrap());
    let [before, after] = [&before, &after]
        .map(|summary| summary.view(Scope::Snapshot, ReferenceFilter::All).unwrap());
    let pair = before.compare_map(
        &after,
        MapQuery {
            grouping: MapGrouping::Files,
            ..MapQuery::default()
        },
    );
    assert_eq!(pair.item_issues, []);
    assert_eq!(
        pair.direction_issues,
        [ComparisonIssue::Layer {
            path: ".",
            layer: Layer::Syntax,
            adapter: None,
            previous: LayerState::NotRequested,
            current: LayerState::Present,
        }]
    );
    assert_eq!(pair.direction_counts.changed, None);
    assert!(!pair.directions.is_empty());
    assert!(pair.directions.iter().all(|row| {
        row.change.is_none()
            && matches!(row.previous, MapObservation::Value(_))
            && matches!(row.current, MapObservation::Value(_))
    }));
}

#[test]
fn pair_checks_build_for_site_flags_even_when_tests_are_included() {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/rust-basic/expected");
    let read = |name| std::fs::read(root.join(name)).unwrap();
    let [before, after] = ["absent", "not-requested"].map(|state| {
        let mut manifest: Value = serde_json::from_slice(&read("manifest.json")).unwrap();
        manifest["scopes"][0]["layers"]["build"] = json!(state);
        let mut builder =
            SnapshotBuilder::begin(&serde_json::to_vec(&manifest).unwrap(), Limits::default())
                .unwrap();
        for table in Table::ALL {
            builder.read_table(table, &read(table.file_name())).unwrap();
        }
        builder.finish().unwrap()
    });
    let [before, after] =
        [&before, &after].map(|snapshot| snapshot.summary(SummaryOptions::default()).unwrap());
    let [before, after] = [&before, &after]
        .map(|summary| summary.view(Scope::Snapshot, ReferenceFilter::All).unwrap());
    let pair = before.compare_map(&after, MapQuery::default());
    assert_eq!(pair.item_issues, []);
    assert_eq!(
        pair.direction_issues,
        [ComparisonIssue::Layer {
            path: ".",
            layer: Layer::Build,
            adapter: None,
            previous: LayerState::Absent,
            current: LayerState::NotRequested,
        }]
    );
    assert!(before.compare(&after).cycles.comparable());
}

#[test]
fn pair_distinguishes_unavailable_test_files_from_a_declared_empty_list() {
    use gosanja_viewer_model::structure::summary::{MapObservation, MapQuery};

    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/rust-basic/expected");
    let read = |name| std::fs::read(root.join(name)).unwrap();
    let mut builder = SnapshotBuilder::begin(&read("manifest.json"), Limits::default()).unwrap();
    for table in Table::ALL {
        builder.read_table(table, &read(table.file_name())).unwrap();
    }
    let snapshot = builder.finish().unwrap();
    let prior = snapshot.summary(SummaryOptions::default()).unwrap();
    let current = snapshot
        .summary(SummaryOptions {
            test_files: Some(PolicyTestFiles {
                rule: "layers",
                pattern: PATTERN,
                files: &[],
            }),
            ..SummaryOptions::default()
        })
        .unwrap();
    let [old, new] = [&prior, &current].map(|summary| {
        summary
            .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
            .unwrap()
    });
    let pair = old.compare_map(&new, MapQuery::default());
    assert_eq!(pair.test_files, [false, true]);
    assert!(!pair.items.is_empty());
    for item in &pair.items {
        assert!(matches!(item.previous, MapObservation::Unavailable));
        assert!(matches!(item.current, MapObservation::Value(_)));
        assert_eq!(item.change, None);
        assert_eq!(item.first_changed_file, None);
    }
    assert_eq!(pair.hidden.tests.files, 0);
}

#[test]
fn map_card_details_count_recorded_rows_by_projected_ownership() {
    let snapshot = fixture_with_files_and_gaps(
        false,
        "fixture",
        "present",
        &[],
        &[],
        vec![
            json!({"key":"target","scope":".","kind":"binary","name":"target","src":"adapter:fixture/build"}),
        ],
        vec![
            json!({"gap":"unattributed-references","file":A,"count":12,"src":"core:fixture"}),
            json!({"gap":"position-out-of-range","file":B,"src":"core:fixture"}),
            json!({"gap":"position-out-of-range","file":C,"src":"core:fixture"}),
            json!({"gap":"position-out-of-range","file":TEST,"src":"core:fixture"}),
            json!({"gap":"unresolved-root","target":"target","layer":"build","anchor":{"file":C,"line":0,"col":0},"src":"adapter:fixture/build"}),
            json!({"gap":"skipped-file","file":"lib/unindexed.rs","src":"core:fixture"}),
            json!({"gap":"document-outside-root","src":"core:fixture"}),
        ],
    );
    let modules = [
        PolicyModule {
            name: "overlap",
            declaration: "overlap",
            files: &[A, B],
        },
        PolicyModule {
            name: "service",
            declaration: "service",
            files: &[C, TEST, B],
        },
    ];
    let summary = snapshot
        .summary(SummaryOptions {
            modules: &modules,
            ..SummaryOptions::default()
        })
        .unwrap();
    let service = MapItemId::PolicyModule("service");
    let overlap = MapItemId::PolicyModule("overlap");
    let fallback = MapItemId::Directory("app");
    let expanded = [
        service,
        MapItemId::ModuleDirectory {
            module: "service",
            path: "lib",
        },
    ];
    let query = MapQuery {
        grouping: MapGrouping::PolicyModules,
        expanded: &expanded,
        ..MapQuery::default()
    };
    let root = summary.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
    let details = root.map_card_details(query);
    assert_eq!(root.hidden_test_files(), 0);
    assert_eq!(details[&service].recorded_gaps, 3);
    assert_eq!(details[&service].hidden_test_files, 0);
    assert_eq!(details[&overlap].recorded_gaps, 1);
    assert_eq!(details[&fallback].recorded_gaps, 1);
    assert_eq!(
        details[&MapItemId::ModuleDirectory {
            module: "service",
            path: "lib/tests"
        }]
            .recorded_gaps,
        1
    );
    assert_eq!(
        root.gap_kinds().iter().map(|row| row.rows).sum::<usize>(),
        7
    );
    assert_eq!(
        details[&service].recorded_gaps
            + details[&overlap].recorded_gaps
            + details[&fallback].recorded_gaps
            + 2,
        7
    );

    let hidden = summary
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    let details = hidden.map_card_details(query);
    assert_eq!(details[&service].recorded_gaps, 3);
    assert_eq!(details[&service].hidden_test_files, 1);
    assert_eq!(details[&overlap].hidden_test_files, 0);
    assert_eq!(details[&fallback].hidden_test_files, 0);
    let scope = summary
        .view(
            Scope::PolicyModule("service"),
            ReferenceFilter::ExcludeTests,
        )
        .unwrap();
    assert_eq!(scope.hidden_test_files(), 1);
    assert_eq!(
        scope.gap_kinds().iter().map(|row| row.rows).sum::<usize>(),
        4
    );
}

fn representative_file_fixture() -> SnapshotModel {
    let earlier_names = (0..50)
        .map(|index| format!("mixed/a{index:02}.rs"))
        .collect::<Vec<_>>();
    let mut extra_files = vec![
        "a/b/mod.rs",
        "mixed/index.ts",
        "mixed/lib.rs",
        "mixed/main.go",
        "mixed/nested/mod.rs",
        "bin/a.go",
        "bin/main.go",
        "main.ts",
        "named/a.go",
        "named/named.go",
        "program/a.ts",
        "program/main.ts",
        "program/program.ts",
        "rust_mode/lib.rs",
        "rust_mode/mod.rs",
        "rust_main/main.rs",
        "rust_main/rust_main.rs",
        "rust_named/rust_named.rs",
        "script/index.mts",
        "script/index.ts",
        "script/main.ts",
        "site/a.js",
        "site/site.js",
        "site/site.jsx",
        "ties/a/lib.rs",
        "ties/z/lib.rs",
        "very-long-directory/main.go",
    ];
    extra_files.extend(earlier_names.iter().map(String::as_str));
    fixture_with_files_and_gaps(
        false,
        "fixture",
        "present",
        &extra_files,
        &[],
        vec![
            json!({"key":"script-build","scope":".","kind":"binary","name":"script","src":"adapter:fixture/build"}),
        ],
        vec![json!({"gap":"skipped-file","file":"bin/lib.rs","src":"core:fixture"})],
    )
}

#[test]
fn directory_representative_is_independent_of_the_file_listing_page() {
    let snapshot = representative_file_fixture();
    let visibility = snapshot.test_visibility(TestView::Include);
    let selection = FileSelection::default();
    let first = snapshot
        .visible_file_children(
            "mixed",
            selection,
            &visibility,
            PageRequest {
                offset: 0,
                limit: 50,
            },
        )
        .unwrap();
    assert_eq!(first.next_offset, Some(50));
    assert!(first.items.iter().all(|node| match node {
        gosanja_viewer_model::FileNode::File(row) => row.path != "mixed/lib.rs",
        _ => true,
    }));
    for (directory, expected) in [
        ("mixed", Some("mixed/lib.rs")),
        ("bin", Some("bin/main.go")),
        ("named", Some("named/named.go")),
        ("program", Some("program/main.ts")),
        ("rust_mode", Some("rust_mode/mod.rs")),
        ("rust_main", Some("rust_main/main.rs")),
        ("rust_named", Some("rust_named/rust_named.rs")),
        ("script", Some("script/index.ts")),
        ("site", Some("site/site.js")),
        ("ties", None),
        (".", Some("main.ts")),
        ("", Some("main.ts")),
    ] {
        assert_eq!(
            snapshot
                .representative_file_in_directory(directory, selection, &visibility)
                .unwrap(),
            expected
        );
    }
    let hidden = snapshot.test_visibility(TestView::HideTests);
    assert_eq!(
        snapshot
            .representative_file_in_directory("script", selection, &hidden)
            .unwrap(),
        Some("script/index.mts")
    );
    let hide_test_files = FileSelection {
        hide_tests: true,
        ..selection
    };
    assert_eq!(
        snapshot
            .representative_file_in_directory("script", hide_test_files, &visibility)
            .unwrap(),
        Some("script/index.mts")
    );
    let script_target = FileSelection {
        target: Some("script-build"),
        ..selection
    };
    assert_eq!(
        snapshot
            .representative_file_in_directory("script", script_target, &visibility)
            .unwrap(),
        Some("script/main.ts")
    );
}

#[test]
fn policy_representative_uses_the_entry_priority_and_visible_members() {
    let snapshot = representative_file_fixture();
    let modules = [
        PolicyModule {
            name: "mixed",
            declaration: "mixed",
            files: &[
                "mixed/index.ts",
                "mixed/main.go",
                "mixed/lib.rs",
                "mixed/nested/mod.rs",
            ],
        },
        PolicyModule {
            name: "tie",
            declaration: "tie",
            files: &["ties/z/lib.rs", "ties/a/lib.rs"],
        },
        PolicyModule {
            name: "absent",
            declaration: "absent",
            files: &[A],
        },
        PolicyModule {
            name: "depth",
            declaration: "depth",
            files: &["a/b/mod.rs", "very-long-directory/main.go"],
        },
    ];
    let tests = PolicyTestFiles {
        rule: "fixtures",
        pattern: ".*",
        files: &["mixed/lib.rs"],
    };
    let summary = snapshot
        .summary(SummaryOptions {
            modules: &modules,
            test_files: Some(tests),
        })
        .unwrap();
    let query = MapQuery {
        grouping: MapGrouping::PolicyModules,
        ..MapQuery::default()
    };
    for (filter, expected) in [
        (ReferenceFilter::All, "mixed/lib.rs"),
        (ReferenceFilter::ExcludeTests, "mixed/main.go"),
    ] {
        let view = summary.view(Scope::Snapshot, filter).unwrap();
        let details = view.map_card_details(query);
        assert_eq!(
            details[&MapItemId::PolicyModule("mixed")].representative_file,
            Some(expected)
        );
        assert_eq!(
            details[&MapItemId::PolicyModule("tie")].representative_file,
            Some("ties/a/lib.rs")
        );
        assert_eq!(
            details[&MapItemId::PolicyModule("absent")].representative_file,
            None
        );
        assert_eq!(
            details[&MapItemId::PolicyModule("depth")].representative_file,
            Some("very-long-directory/main.go")
        );
    }
}
