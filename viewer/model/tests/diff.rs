#[path = "support/diff.rs"]
mod fixture;

use gosanja_viewer_model::diff::{
    CandidateHold, CompareSide, DiffBuilder, DiffFilter, DiffOptions, DiffQueryError, DiffTable,
    EdgePolicy, ImpactKind, ImpactRow, ModuleId, ModuleRule, Observation, RawDiffRow,
    SurfaceClassification, TestEvidence, TestView, VisibilityRule,
};
use gosanja_viewer_model::structure::summary::{
    MapChange, MapGrouping, MapItemId, MapQuery, PolicyModule, ReferenceFilter, Scope,
    SummaryOptions,
};
use gosanja_viewer_model::{Limits, LoadErrorKind, PageRequest, SnapshotBuilder, Table};
use serde_json::json;
use std::fs;
use std::path::Path;

use fixture::{entity, example, jsonl, load, options, snapshot, try_load};

fn snapshot_directory(root: &Path) -> gosanja_viewer_model::SnapshotModel {
    let mut loader = SnapshotBuilder::begin(
        &fs::read(root.join("manifest.json")).unwrap(),
        Limits::default(),
    )
    .unwrap();
    for table in Table::ALL {
        loader
            .read_table(table, &fs::read(root.join(table.file_name())).unwrap())
            .unwrap();
    }
    loader.finish().unwrap()
}

fn encoded_rows<T: serde::Serialize>(rows: &[T]) -> Vec<u8> {
    jsonl(
        &rows
            .iter()
            .map(|row| serde_json::to_value(row).unwrap())
            .collect::<Vec<_>>(),
    )
}

#[test]
fn scoped_diff_rederives_a_failed_producer_hold() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/multi-language");
    let old = snapshot_directory(&root.join("expected"));
    let new = snapshot_directory(&root.join("expected-partial"));
    assert_eq!(old.file_adapter("nested/src/index.ts"), Some("typescript"));
    assert_eq!(new.file_adapter("nested/main.go"), Some("go"));
    assert_eq!(new.unavailable_scopes()[0].path, "nested");
    let dir = root.join("expected-diff");
    let bytes = fs::read(dir.join("manifest.json")).unwrap();
    let load = |bytes: &[u8]| {
        let mut diff = DiffBuilder::begin(bytes, Limits::default()).unwrap();
        for table in DiffTable::ALL {
            diff.read_table(table, &fs::read(dir.join(table.file_name())).unwrap())
                .unwrap();
        }
        diff.finish(&old, &new, &DiffOptions::default())
    };
    let model = load(&bytes).unwrap();
    assert_eq!(
        model
            .overview(TestView::Include)
            .raw_counts
            .entities
            .removed,
        0
    );
    let mut forged: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    forged["old"]["context"] = json!({"target": "linux-amd64"});
    let error = load(&serde_json::to_vec(&forged).unwrap()).unwrap_err();
    assert_eq!(error.kind, LoadErrorKind::Malformed);
    let mut forged: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    forged["coverage"] = json!([]);
    let error = load(&serde_json::to_vec(&forged).unwrap()).unwrap_err();
    assert_eq!(error.kind, LoadErrorKind::Malformed);
    assert!(error.detail.contains("scoped diff"), "{error}");
}

#[test]
fn paired_map_keeps_observed_rust_directions_when_typescript_is_unavailable() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/multi-language");
    let snapshots =
        ["expected", "expected-partial"].map(|name| snapshot_directory(&root.join(name)));
    let summaries = snapshots
        .each_ref()
        .map(|snapshot| snapshot.summary(SummaryOptions::default()).unwrap());
    let [before, after] = summaries
        .each_ref()
        .map(|summary| summary.view(Scope::Snapshot, ReferenceFilter::All).unwrap());
    let map = before.compare_map(
        &after,
        MapQuery {
            grouping: MapGrouping::Files,
            ..MapQuery::default()
        },
    );
    assert_ne!(map.direction_issues, []);
    assert_eq!(map.direction_counts.removed, None);
    assert!(
        map.directions.iter().any(|row| {
            row.from == MapItemId::File("src/lib.rs")
                && row.to == MapItemId::File("src/views.rs")
                && row.change == Some(MapChange::Retained)
        }),
        "{:#?}",
        map.directions
    );
    let ([old, new], omitted) = before.shared_capture(&after).unwrap();
    assert_eq!(omitted.len(), 1);
    let unavailable = omitted.first().unwrap();
    assert_eq!(
        (unavailable.path, unavailable.adapter),
        ("nested", Some("typescript"))
    );
    assert_eq!(old.counts().files, 3);
    assert_eq!(new.counts().files, 3);
    let shared = old.compare_map(&new, MapQuery::default());
    assert_eq!(shared.item_issues, []);
    assert_eq!(shared.direction_issues, []);
    assert_eq!(shared.cycle_issues, []);
    assert_eq!(shared.direction_counts.removed, Some(0));
}

#[test]
fn a_scoped_policy_frame_keeps_folders_outside_the_policy_module() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/multi-language");
    let snapshot = snapshot_directory(&root.join("expected"));
    let modules = [PolicyModule {
        name: "go-code",
        declaration: "nested/main.go",
        files: &["nested/main.go"],
    }];
    let summary = snapshot
        .summary(SummaryOptions {
            modules: &modules,
            ..SummaryOptions::default()
        })
        .unwrap();
    let view = summary.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
    let map = view.filtered_map(MapQuery {
        grouping: MapGrouping::PolicyModules,
        ..MapQuery::default()
    });
    assert!(map.items.iter().any(|item| {
        item.id == MapItemId::Directory("nested/src")
            && item.parent == Some(MapItemId::Directory("nested"))
            && item.counts.files == 1
    }));
}

#[test]
fn diff_loader_accepts_nonempty_core_output() {
    use gosanja_schema::snapshot::{RefRole, Rel, RelationRow};

    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/diff-basic");
    let old_path = fixtures.join("old/expected");
    let new_path = fixtures.join("new/expected");
    let product = gosanja_core::diff::compare(&old_path, &new_path).unwrap();
    assert!(product.manifest.counts.entities.added > 0);
    assert!(product.manifest.counts.entities.removed > 0);
    assert!(product.manifest.counts.entities.changed > 0);
    assert_ne!(product.relations, []);
    let old = snapshot_directory(&old_path);
    let new = snapshot_directory(&new_path);
    let mut loader = DiffBuilder::begin(
        &serde_json::to_vec(&product.manifest).unwrap(),
        Limits::default(),
    )
    .unwrap();
    for (table, data) in DiffTable::ALL.into_iter().zip([
        encoded_rows(&product.entities),
        encoded_rows(&product.externals),
        encoded_rows(&product.relations),
        encoded_rows(&product.candidates),
    ]) {
        loader.read_table(table, &data).unwrap();
    }
    let model = loader.finish(&old, &new, &DiffOptions::default()).unwrap();
    assert_eq!(
        model.overview(TestView::Include).raw_counts,
        product.manifest.counts
    );
    let raw = model
        .raw_rows(DiffTable::Relations, PageRequest::default())
        .unwrap();
    assert_eq!(raw.visibility.matching, product.relations.len());
    assert!(
        raw.items
            .iter()
            .zip(&product.relations)
            .all(|(actual, expected)| *actual == RawDiffRow::Relation(expected))
    );

    let relations = fs::read_to_string(old_path.join("relations.jsonl")).unwrap();
    let mut expected = 0;
    for row in relations
        .lines()
        .map(|row| serde_json::from_str::<RelationRow>(row).unwrap())
    {
        if row.rel == Rel::Ref {
            let roles = row.roles.as_deref().unwrap_or_default();
            for site in row.sites.iter().flatten() {
                assert!(old.has_reference_site(
                    &row.from,
                    &row.to,
                    roles,
                    site.file(),
                    site.range()
                ));
                assert!(!old.has_reference_site(
                    &row.from,
                    &row.to,
                    &[RefRole::Unknown],
                    site.file(),
                    site.range()
                ));
                assert_eq!(
                    model.reference_site_ordinal(
                        CompareSide::Old,
                        &old,
                        (&row.from, &row.to),
                        roles,
                        site.file(),
                        site.range()
                    ),
                    Some(expected)
                );
                expected += 1;
            }
        }
    }
    assert_eq!(model.reference_site_count(CompareSide::Old), expected);
}

#[test]
fn a_diff_names_the_builds_of_its_snapshots() {
    let linux = json!({"target": "linux-amd64"});
    let windows = json!({"target": "windows-amd64", "features": ["debug"]});
    let (mut old, mut new, mut packet) = example();
    old.manifest["scopes"][0]["context"] = linux.clone();
    new.manifest["scopes"][0]["context"] = windows.clone();
    let (old, new) = (snapshot(&old), snapshot(&new));
    for (contexts, accepted) in [
        ([Some(&linux), Some(&windows)], true),
        ([Some(&linux), Some(&linux)], false),
        ([Some(&linux), None], false),
    ] {
        for (side, context) in ["old", "new"].into_iter().zip(contexts) {
            let side = packet.manifest[side].as_object_mut().unwrap();
            side.remove("context");
            side.extend(context.map(|context| ("context".to_owned(), context.clone())));
        }
        let loaded = try_load(&packet, [&old, &new], &options());
        assert_eq!(loaded.is_ok(), accepted, "{contexts:?}");
    }
}

#[test]
fn diff_loader_rejects_invalid_packets() {
    let (old, new, mut packet) = example();
    let old = snapshot(&old);
    let new = snapshot(&new);
    for refused in ["0.9", "0.10"] {
        packet.manifest["schema"] = json!(refused);
        assert_eq!(
            DiffBuilder::begin(
                &serde_json::to_vec(&packet.manifest).unwrap(),
                Limits::default()
            )
            .unwrap_err()
            .kind,
            LoadErrorKind::Version
        );
    }
    packet.manifest["schema"] = json!("0.12");
    let manifest = serde_json::to_vec(&packet.manifest).unwrap();
    assert_eq!(
        DiffBuilder::begin(
            &manifest,
            Limits {
                snapshot_bytes: manifest.len() - 1,
                ..Limits::default()
            }
        )
        .unwrap_err()
        .kind,
        LoadErrorKind::Limit
    );
    let loader = || DiffBuilder::begin(&manifest, Limits::default()).unwrap();
    assert_eq!(
        loader()
            .read_table(DiffTable::Entities, b"{}")
            .unwrap_err()
            .kind,
        LoadErrorKind::Malformed
    );
    assert_eq!(
        loader()
            .read_table(DiffTable::Entities, b"")
            .unwrap_err()
            .kind,
        LoadErrorKind::Count
    );
    assert_eq!(
        loader()
            .read_table(DiffTable::Relations, b"")
            .unwrap_err()
            .kind,
        LoadErrorKind::TableOrder
    );
    assert_eq!(
        loader().finish(&old, &new, &options()).unwrap_err().kind,
        LoadErrorKind::MissingTable
    );
    let finish = |tables: &[Vec<serde_json::Value>; 4], old, new| {
        let mut builder = loader();
        for (table, rows) in DiffTable::ALL.into_iter().zip(tables) {
            builder.read_table(table, &jsonl(rows))?;
        }
        builder.finish(old, new, &options())
    };
    assert_eq!(
        finish(&packet.tables, &new, &old).unwrap_err().file,
        "manifest.json"
    );
    let mut bad = packet.tables.clone();
    bad[2][0]["to"]["new"] = json!("missing");
    let error = finish(&bad, &old, &new).unwrap_err();
    assert_eq!(
        (error.kind, error.file, error.line),
        (LoadErrorKind::Dangling, "relations.jsonl", Some(1))
    );
    let mut bad = packet.tables;
    bad[3][1]["rank"] = json!(1);
    assert_eq!(
        finish(&bad, &old, &new).unwrap_err().kind,
        LoadErrorKind::Duplicate
    );
}

#[test]
fn diff_verdict_and_coverage() {
    let (old, new, packet) = example();
    let model = load(&packet, [&snapshot(&old), &snapshot(&new)], &options());
    let full = model.overview(TestView::default());
    let hidden = model.overview(TestView::HideTests);
    assert_eq!(
        (
            full.entity_counts.added,
            full.entity_counts.removed,
            full.entity_counts.changed
        ),
        (4, 1, 2)
    );
    assert_eq!(
        (
            hidden.entity_counts.added,
            hidden.entity_visibility.unfiltered,
            hidden.entity_visibility.excluded
        ),
        (3, 7, 1)
    );
    assert_eq!(full.entity_visibility.excluded, 0);
    assert_eq!(full.entity_visibility.test_only, 1);
    assert_eq!(full.coverage.new.gaps["unattributed-references"], 1);
    assert!(hidden.coverage.old.missing_test_build_evidence);
    assert_eq!(full.coverage.not_compared.len(), 2);
    let empty = model
        .impact(
            ImpactKind::Internal,
            DiffFilter::default(),
            PageRequest {
                offset: usize::MAX,
                limit: 2,
            },
        )
        .unwrap();
    assert_eq!(empty.items, []);
    assert_eq!(empty.coverage, &full.coverage);
}

fn find_entity<'a>(
    items: &[ImpactRow<'a>],
    sought: &str,
) -> &'a gosanja_viewer_model::diff::EntityImpact {
    items
        .iter()
        .find_map(|row| match row {
            ImpactRow::Entity(row)
                if row
                    .new
                    .as_ref()
                    .or(row.old.as_ref())
                    .is_some_and(|side| side.canonical_key == sought) =>
            {
                Some(*row)
            }
            _ => None,
        })
        .unwrap()
}

#[test]
fn diff_impact_and_anchors() {
    let (old, new, packet) = example();
    let (old, new) = (snapshot(&old), snapshot(&new));
    let no_profile = load(&packet, [&old, &new], &DiffOptions::default());
    let page = PageRequest::default();
    let raw = no_profile
        .impact(ImpactKind::PublicSurface, DiffFilter::default(), page)
        .unwrap();
    assert_eq!(raw.items, []);
    let raw = no_profile
        .impact(ImpactKind::Internal, DiffFilter::default(), page)
        .unwrap();
    assert_eq!(raw.visibility.matching_unclassified, raw.items.len());
    let visibility = find_entity(&raw.items, "worker");
    assert_eq!(
        visibility.new.as_ref().unwrap().visibility.as_deref(),
        Some("limited")
    );
    let model = load(&packet, [&old, &new], &options());
    let public = model
        .impact(ImpactKind::PublicSurface, DiffFilter::default(), page)
        .unwrap();
    let member = public
        .items
        .iter()
        .find_map(|row| match row {
            ImpactRow::Entity(row) => row
                .new
                .as_ref()
                .filter(|side| side.canonical_key == "member"),
            _ => None,
        })
        .unwrap();
    assert!(member.heuristic_visibility.unwrap().inherited);
    assert_eq!(member.name, "member");
    assert_eq!(member.parent_name.as_deref(), Some("enum"));
    let mut public_transition = options();
    public_transition.visibility.push(VisibilityRule::Written {
        token: "limited".into(),
        kind: None,
        public: true,
    });
    let classified = load(&packet, [&old, &new], &public_transition);
    let items = classified
        .impact(ImpactKind::PublicSurface, DiffFilter::default(), page)
        .unwrap();
    let worker = find_entity(&items.items, "worker");
    assert_eq!(worker.surface, SurfaceClassification::Public);
    assert_eq!(
        worker.visibility_change().unwrap().new.as_deref(),
        Some("limited")
    );

    assert_eq!(
        (
            member.anchors[0].file_bytes,
            member.anchors[0].file_sha256.as_str()
        ),
        (40, fixture::DIGEST)
    );
    assert!(matches!(
        member.observations[0],
        Observation::NearbyGap { .. }
    ));
    let internal = model
        .impact(
            ImpactKind::Internal,
            DiffFilter {
                exclude_lines_outline_only: true,
                ..Default::default()
            },
            page,
        )
        .unwrap();
    assert_eq!(
        (
            internal.visibility.lines_outline_only,
            internal.visibility.excluded
        ),
        (1, 1)
    );
    let candidates = model
        .impact(ImpactKind::RenameCandidates, DiffFilter::default(), page)
        .unwrap();
    assert_eq!(candidates.items.len(), 2);
    let ImpactRow::Candidate(first) = candidates.items[0] else {
        panic!("missing candidate")
    };
    assert_eq!(
        (first.row.rank, first.row.score, first.next_margin),
        (1, 600_000, Some(0))
    );
    assert!(first.held.contains(&CandidateHold::TiedScore));
    assert_eq!(first.old.anchors[0].name.start(), (12, 0));
}

#[test]
fn diff_module_graph_and_treemap() {
    let (old, new, packet) = example();
    let model = load(&packet, [&snapshot(&old), &snapshot(&new)], &options());
    let page = PageRequest::default();
    let modules = model.modules(TestView::Include, page).unwrap();
    let hidden = model.modules(TestView::HideTests, page).unwrap();
    assert_eq!((modules.items.len(), hidden.items.len()), (4, 3));
    assert_eq!(modules.visibility.test_only, 1);
    assert_eq!(hidden.visibility.excluded, 1);
    let app = modules
        .items
        .iter()
        .find(|row| row.path == "app/main")
        .unwrap();
    let core = modules
        .items
        .iter()
        .find(|row| row.path == "core/middle")
        .unwrap();
    let schema = modules
        .items
        .iter()
        .find(|row| row.path == "schema/api")
        .unwrap();
    assert!(app.layer < core.layer && core.layer < schema.layer);
    assert_eq!(
        hidden
            .items
            .iter()
            .find(|row| row.path == "app/main")
            .unwrap()
            .ordinal,
        app.ordinal
    );
    let edges = model.edges(TestView::Include, page).unwrap();
    let added = edges
        .items
        .iter()
        .find(|e| e.from == app.id && e.to == schema.id)
        .unwrap();
    assert_eq!(added.delta(TestView::Include), 1);
    let unchanged = edges
        .items
        .iter()
        .find(|e| e.from == app.id && e.to == core.id)
        .unwrap();
    assert_eq!(unchanged.delta(TestView::Include), 0);
    assert_eq!(edges.visibility.test_only, 1);
    assert_eq!(
        edges
            .items
            .iter()
            .find(|e| e.from == app.id && e.to == schema.id)
            .unwrap()
            .recorded,
        [1, 2]
    );
    assert_eq!(
        edges
            .items
            .iter()
            .find(|e| e.from == core.id && e.to == schema.id)
            .unwrap()
            .delta(TestView::Include),
        -1
    );
    assert!(
        edges
            .items
            .iter()
            .any(|e| e.reverse && e.policy == EdgePolicy::Violation)
    );
    assert!(
        edges
            .items
            .iter()
            .any(|e| e.policy == EdgePolicy::AllowedTestOnly)
    );
    let tree = model
        .treemap_entities(app.id, TestView::HideTests, page)
        .unwrap();
    assert_eq!(tree.visibility.test_only, 1);
    let root = tree.items.iter().find(|row| row.name == "root").unwrap();
    assert!(root.contains_children);
    assert_eq!(root.weight(TestView::Include), None);
    let worker = tree.items.iter().find(|row| row.name == "worker").unwrap();
    assert_eq!(worker.weight(TestView::Include), Some(5));
}

#[test]
fn module_reference_pages_use_the_same_first_sites_as_the_counts() {
    use gosanja_schema::{position::Range, snapshot::RefRole};

    let (old, new, packet) = example();
    let model = load(&packet, [&snapshot(&old), &snapshot(&new)], &options());
    let all = PageRequest::default();
    for tests in [TestView::Include, TestView::HideTests] {
        for edge in model.edges(tests, all).unwrap().items {
            for (index, side) in [CompareSide::Old, CompareSide::New].into_iter().enumerate() {
                let sites = model
                    .edge_sites(side, edge.from, edge.to, tests, all)
                    .unwrap();
                assert_eq!(sites.items.len(), edge.counts(tests)[index] as usize);
                assert_eq!(
                    sites.visibility.test_only,
                    (edge.recorded[index] - edge.without_tests[index]) as usize
                );
                for (offset, expected) in sites.items.iter().enumerate() {
                    let one = model
                        .edge_sites(
                            side,
                            edge.from,
                            edge.to,
                            tests,
                            PageRequest { offset, limit: 1 },
                        )
                        .unwrap();
                    assert_eq!(one.items, [*expected]);
                    assert_eq!(
                        one.next_offset,
                        (offset + 1 < sites.items.len()).then_some(offset + 1)
                    );
                }
            }
        }
    }
    let modules = model.modules(TestView::Include, all).unwrap().items;
    let module = |path| modules.iter().find(|m| m.path == path).unwrap().id;
    let sites = model
        .edge_sites(
            CompareSide::New,
            module("app/main"),
            module("schema/api"),
            TestView::Include,
            all,
        )
        .unwrap();
    let site = sites
        .items
        .iter()
        .find(|site| site.roles.as_ref() == [RefRole::Read])
        .unwrap();
    assert_eq!(
        (site.path.as_ref(), site.from.as_ref(), site.to.as_ref()),
        ("app/main", "root", "enum")
    );
    assert_eq!(site.range, Range([2, 0, 2, 1]));
    assert_eq!(site.counterpart_from.as_deref(), Some("root"));
    assert_eq!(site.retained, Some(false));
    assert!(sites.items.iter().any(|site| site.retained == Some(true)));
    assert_eq!(
        model
            .edge_paths(module("app/main"), module("schema/api"), TestView::Include)
            .unwrap(),
        [vec!["app/main"], vec!["app/main"]],
    );
    assert!(
        model
            .edge_sites(
                CompareSide::Old,
                ModuleId(u32::MAX),
                module("schema/api"),
                TestView::Include,
                all
            )
            .is_err()
    );
    let (from, to) = (module("tests/check"), module("app/main"));
    let production = model
        .edge_sites(CompareSide::New, from, to, TestView::HideTests, all)
        .unwrap();
    assert_eq!(
        production.items,
        [] as [&gosanja_viewer_model::diff::ModuleReference; 0]
    );
    assert_eq!(production.visibility.test_only, 1);
    let included = model
        .edge_sites(CompareSide::New, from, to, TestView::Include, all)
        .unwrap();
    assert_eq!(included.items.len(), 1);
    assert!(included.items[0].test);
    assert_eq!(included.items[0].path.as_ref(), "tests/check");
    assert_eq!(
        model.edge_paths(from, to, TestView::Include).unwrap(),
        [vec![], vec!["tests/check"]],
    );
    assert_eq!(
        model.edge_paths(from, to, TestView::HideTests).unwrap(),
        [Vec::<&str>::new(), vec![]],
    );
}

#[test]
fn reference_ordinals_follow_original_rows_and_survive_page_filters() {
    use gosanja_schema::{position::Range, snapshot::RefRole};

    let (mut old, mut new, mut packet) = example();
    new.tables[4][1]["sites"]
        .as_array_mut()
        .unwrap()
        .push(json!(["app/main", 2, 0, 2, 1]));
    for (side, snapshot) in [("old", &mut old), ("new", &mut new)] {
        snapshot.tables[4].insert(
            0,
            json!({
                "from": "worker", "to": "enum", "rel": "implements",
                "sites": [["app/main", 2, 0, 2, 1]], "src": "test"
            }),
        );
        let rows = json!(snapshot.tables[4].len());
        snapshot.manifest["counts"]["relations"] = rows.clone();
        packet.manifest[side]["counts"]["relations"] = rows;
    }
    let snapshots = [snapshot(&old), snapshot(&new)];
    let model = load(&packet, snapshots.each_ref(), &options());
    assert_eq!(model.reference_site_count(CompareSide::Old), 3);
    assert_eq!(model.reference_site_count(CompareSide::New), 6);
    let middle_second = |side, snapshot| {
        model.reference_site_ordinal(
            side,
            snapshot,
            ("root", "middle"),
            &[],
            "app/main",
            Range([2, 0, 2, 1]),
        )
    };
    assert_eq!(middle_second(CompareSide::New, &snapshots[1]), Some(2));
    assert_eq!(middle_second(CompareSide::Old, &snapshots[0]), None);
    assert_eq!(
        model.reference_site_ordinal(
            CompareSide::New,
            &snapshots[1],
            ("root", "enum"),
            &[RefRole::Read],
            "app/main",
            Range([2, 0, 2, 1]),
        ),
        Some(3)
    );

    let all = PageRequest::default();
    for tests in [TestView::Include, TestView::HideTests] {
        for edge in model.edges(tests, all).unwrap().items {
            for (index, side) in [CompareSide::Old, CompareSide::New].into_iter().enumerate() {
                let sites = model
                    .edge_sites(side, edge.from, edge.to, tests, all)
                    .unwrap();
                let indexed = model
                    .edge_sites_with_ordinals(side, edge.from, edge.to, tests, all)
                    .unwrap();
                assert_eq!(indexed.items.len(), sites.items.len());
                for ((site, ordinal), expected) in indexed.items.iter().zip(&sites.items) {
                    assert_eq!(site, expected);
                    assert_eq!(
                        model.reference_site_ordinal(
                            side,
                            &snapshots[index],
                            (&site.from, &site.to),
                            &site.roles,
                            &site.path,
                            site.range,
                        ),
                        Some(*ordinal)
                    );
                }
            }
        }
    }
}

#[test]
fn mixed_module_direction_hides_only_its_test_reference_and_path() {
    let (old, mut new, mut packet) = example();
    new.tables[4].push(json!({
        "from":"check","to":"enum","rel":"ref","roles":[],
        "sites":[["tests/check",2,0,2,1]],"src":"test"
    }));
    let count = new.tables[4].len();
    new.manifest["counts"]["relations"] = json!(count);
    packet.manifest["new"]["counts"]["relations"] = json!(count);
    packet.manifest["counts"]["relations"]["added"] = json!(4);
    packet.tables[2].push(json!({
        "change":"added","from":{"old":"check","new":"check"},
        "to":{"old":"enum","new":"enum"},"rel":"ref","roles":[]
    }));
    let mut options = options();
    let test = options
        .modules
        .rules
        .iter_mut()
        .find(|rule| rule.path == "tests/check")
        .unwrap();
    test.module = "app/main".into();
    test.cluster = "CLI".into();
    options.modules.allowed_dependencies = None;
    let model = load(&packet, [&snapshot(&old), &snapshot(&new)], &options);
    let page = PageRequest::default();
    let modules = model.modules(TestView::Include, page).unwrap().items;
    let id = |path| {
        modules
            .iter()
            .find(|module| module.path == path)
            .unwrap()
            .id
    };
    let (from, to) = (id("app/main"), id("schema/api"));
    let included = model
        .edge_sites(CompareSide::New, from, to, TestView::Include, page)
        .unwrap();
    let hidden = model
        .edge_sites(CompareSide::New, from, to, TestView::HideTests, page)
        .unwrap();
    assert_eq!(included.items.len(), 3);
    assert_eq!(included.visibility.test_only, 1);
    assert_eq!(hidden.items.len(), 2);
    assert!(
        hidden
            .items
            .iter()
            .all(|site| site.path.as_ref() == "app/main")
    );
    assert_eq!(
        model.edge_paths(from, to, TestView::Include).unwrap(),
        [vec!["app/main"], vec!["app/main", "tests/check"]],
    );
    assert_eq!(
        model.edge_paths(from, to, TestView::HideTests).unwrap(),
        [vec!["app/main"], vec!["app/main"]],
    );
}

#[test]
fn references_to_an_unpaired_endpoint_have_no_retention_verdict() {
    let (old, mut new, mut packet) = example();
    new.tables[4].extend([
        json!({"from":"root","to":"alt","rel":"ref","roles":[],"sites":[["app/main",3,0,3,1]],"src":"test"}),
        json!({"from":"alt","to":"root","rel":"ref","roles":[],"sites":[["core/middle",13,0,13,1]],"src":"test"}),
    ]);
    let count = new.tables[4].len();
    new.manifest["counts"]["relations"] = json!(count);
    packet.manifest["new"]["counts"]["relations"] = json!(count);
    let model = load(&packet, [&snapshot(&old), &snapshot(&new)], &options());
    let view = TestView::Include;
    let page = PageRequest::default();
    let modules = model.modules(view, page).unwrap().items;
    let module = |path| modules.iter().find(|row| row.path == path).unwrap().id;
    let (app, core) = (module("app/main"), module("core/middle"));
    for (from, to, key, counterpart) in
        [(app, core, "root", Some("root")), (core, app, "alt", None)]
    {
        let sites = model
            .edge_sites(CompareSide::New, from, to, view, page)
            .unwrap();
        let site = sites
            .items
            .iter()
            .find(|site| {
                site.from.as_ref() == key
                    && (site.from.as_ref() == "alt" || site.to.as_ref() == "alt")
            })
            .unwrap();
        assert_eq!(site.retained, None);
        assert_eq!(site.counterpart_from.as_deref(), counterpart);
    }
}

#[test]
fn counted_reference_identity_uses_the_recorded_role_set() {
    let (mut old, mut new, packet) = example();
    old.tables[4][0]["roles"] = json!(["read"]);
    let added = new.tables[4]
        .iter_mut()
        .find(|row| row["roles"] == json!(["read"]))
        .unwrap();
    added["roles"] = json!(["read", "read"]);

    let model = load(&packet, [&snapshot(&old), &snapshot(&new)], &options());
    let view = TestView::Include;
    let page = PageRequest::default();
    let modules = model.modules(view, page).unwrap().items;
    let module = |path| modules.iter().find(|row| row.path == path).unwrap().id;
    let sites = model
        .edge_sites(
            CompareSide::New,
            module("app/main"),
            module("schema/api"),
            view,
            page,
        )
        .unwrap();
    let repeated_role = sites
        .items
        .iter()
        .find(|site| site.roles.len() == 2)
        .unwrap();
    assert_eq!(repeated_role.retained, Some(true));
}

#[test]
fn diff_pagination() {
    let (old, new, packet) = example();
    let model = load(&packet, [&snapshot(&old), &snapshot(&new)], &options());
    let one = model
        .raw_rows(
            DiffTable::Entities,
            PageRequest {
                offset: 0,
                limit: 4,
            },
        )
        .unwrap();
    let two = model
        .raw_rows(
            DiffTable::Entities,
            PageRequest {
                offset: one.next_offset.unwrap(),
                limit: 4,
            },
        )
        .unwrap();
    assert_eq!(two.next_offset, None);
    assert_eq!(one.visibility, two.visibility);
    let all: Vec<_> = one.items.into_iter().chain(two.items).collect();
    assert!(all.iter().all(|row| matches!(row, RawDiffRow::Entity(_))));
    assert_eq!(
        all,
        model
            .raw_rows(DiffTable::Entities, PageRequest::default())
            .unwrap()
            .items
    );
    assert_eq!(
        model
            .raw_rows(
                DiffTable::Entities,
                PageRequest {
                    offset: 0,
                    limit: 201
                }
            )
            .unwrap_err(),
        DiffQueryError::InvalidLimit
    );
}

#[test]
fn mixed_test_rekey_preserves_both_anchors() {
    let (mut old, mut new, mut packet) = example();
    old.tables[1]
        .iter_mut()
        .find(|row| row["key"] == "stable")
        .unwrap()["test"] = json!("cfg");
    new.tables[1]
        .iter_mut()
        .find(|row| row["key"] == "stable")
        .unwrap()["key"] = json!("stable-v2");
    let transition = packet.tables[0]
        .iter_mut()
        .find(|row| row["old"] == "stable")
        .unwrap();
    *transition = json!({"change":"rekeyed","old":"stable","new":"stable-v2"});
    packet.manifest["counts"]["entities"]["changed"] = json!(1);
    packet.manifest["counts"]["entities"]["rekeyed"] = json!(1);
    let model = load(&packet, [&snapshot(&old), &snapshot(&new)], &options());
    assert_eq!(model.overview(TestView::HideTests).entity_counts.rekeyed, 1);
    let changes = model
        .impact(
            ImpactKind::Internal,
            DiffFilter {
                tests: TestView::HideTests,
                ..DiffFilter::default()
            },
            PageRequest::default(),
        )
        .unwrap();
    let rekey = changes
        .items
        .iter()
        .find_map(|row| match row {
            ImpactRow::Entity(entity)
                if entity.change == gosanja_viewer_model::diff::EntityChange::Rekeyed =>
            {
                Some(entity)
            }
            _ => None,
        })
        .unwrap();
    assert!(!rekey.test_only);
    assert_eq!(
        rekey.old.as_ref().unwrap().anchors[0].definition_key,
        "stable"
    );
    assert_eq!(
        rekey.new.as_ref().unwrap().anchors[0].definition_key,
        "stable-v2"
    );
}

#[test]
fn candidate_ranks_must_be_contiguous_and_scores_nonincreasing() {
    let (old, new, mut packet) = example();
    let (old, new) = (snapshot(&old), snapshot(&new));
    for (index, rank, score) in [
        (0, 0, 600_000),
        (0, 2, 600_000),
        (1, 3, 600_000),
        (1, 2, 700_000),
    ] {
        let prior = packet.tables[3][index].clone();
        packet.tables[3][index]["rank"] = json!(rank);
        packet.tables[3][index]["score"] = json!(score);
        // Case (0, 2) starts at two without duplicating an existing rank.
        if index == 0 && rank == 2 {
            packet.tables[3][1]["rank"] = json!(3);
        }
        let error = try_load(&packet, [&old, &new], &options()).unwrap_err();
        assert_eq!(
            (error.kind, error.file, error.line),
            (
                LoadErrorKind::Malformed,
                "candidates.jsonl",
                Some(index + 1)
            )
        );
        packet.tables[3][index] = prior;
        packet.tables[3][1]["rank"] = json!(2);
    }
}

#[test]
fn identical_key_unpaired_addition_and_removal_remain_separate() {
    let (old, new, mut packet) = example();
    let index = packet.tables[0]
        .iter()
        .position(|row| row["old"] == "stable")
        .unwrap();
    packet.tables[0].remove(index);
    packet.tables[0].extend([
        json!({"change":"removed","old":"stable","name":"stable","file":"core/middle"}),
        json!({"change":"added","new":"stable","name":"stable","file":"core/middle"}),
    ]);
    packet.manifest["counts"]["entities"] = json!({"added":5,"removed":2,"changed":1,"rekeyed":0});
    let model = load(&packet, [&snapshot(&old), &snapshot(&new)], &options());
    let rows = model
        .impact(
            ImpactKind::Internal,
            DiffFilter::default(),
            PageRequest::default(),
        )
        .unwrap();
    let stable = rows
        .items
        .iter()
        .filter_map(|row| match row {
            ImpactRow::Entity(row)
                if row
                    .new
                    .as_ref()
                    .or(row.old.as_ref())
                    .is_some_and(|side| side.canonical_key == "stable") =>
            {
                Some((row.old.is_some(), row.new.is_some()))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(stable, [(false, true), (true, false)]);
}

#[test]
fn missing_syntax_does_not_create_a_visibility_transition() {
    let (old, mut new, mut packet) = example();
    new.tables[5].clear();
    new.manifest["scopes"][0]["layers"]["syntax"] = json!("not-requested");
    new.manifest["counts"]["syntax"] = json!(0);
    packet.manifest["new"]["layers"]["syntax"] = json!("not-requested");
    packet.manifest["new"]["counts"]["syntax"] = json!(0);
    packet.manifest["not_compared"] = json!(["calls", "syntax", "test"]);
    packet.tables[0]
        .iter_mut()
        .find(|row| row["old"] == "worker")
        .unwrap()["properties"]
        .as_object_mut()
        .unwrap()
        .remove("visibility");
    let rules = DiffOptions {
        visibility: vec![VisibilityRule::Written {
            token: "closed".into(),
            kind: None,
            public: true,
        }],
        ..DiffOptions::default()
    };
    let model = load(&packet, [&snapshot(&old), &snapshot(&new)], &rules);
    let page = PageRequest::default();
    let public = model
        .impact(ImpactKind::PublicSurface, DiffFilter::default(), page)
        .unwrap();
    assert_eq!(public.items, []);
    let internal = model
        .impact(ImpactKind::Internal, DiffFilter::default(), page)
        .unwrap();
    let worker = find_entity(&internal.items, "worker");
    assert_eq!(worker.surface, SurfaceClassification::Public);
    assert_eq!(
        worker.old.as_ref().unwrap().visibility.as_deref(),
        Some("closed")
    );
    assert_eq!(worker.new.as_ref().unwrap().visibility, None);
    assert_eq!(worker.visibility_change(), None);
    assert_eq!(internal.visibility.unclassified, internal.items.len() - 1);
}

#[test]
fn diff_coverage_counts_unplaced_and_uses_the_same_target_module() {
    let (mut old, mut new, mut packet) = example();
    for (side, snapshot) in [("old", &mut old), ("new", &mut new)] {
        snapshot.tables[1].extend([
            json!({"key":"floating","name":"floating","virtual":true,"src":"scip:test"}),
            json!({"key":"namespace","name":"namespace","parent":"root","virtual":true,"src":"scip:test"}),
        ]);
        snapshot.tables[4].push(json!({
            "from":"middle","to":"namespace","rel":"ref","roles":[],
            "sites":[["core/middle",4,0,4,1]],"src":"core:reference-in-body"
        }));
        for (table, length) in [
            ("entities", snapshot.tables[1].len()),
            ("relations", snapshot.tables[4].len()),
        ] {
            snapshot.manifest["counts"][table] = json!(length);
            packet.manifest[side]["counts"][table] = json!(length);
        }
    }
    let model = load(&packet, [&snapshot(&old), &snapshot(&new)], &options());
    assert_eq!(model.coverage(TestView::Include).unassigned_entities, 1);
    assert_eq!(model.coverage(TestView::HideTests).unassigned_entities, 1);
    assert_eq!(
        model.coverage(TestView::Include).unassigned_reference_rows,
        [0, 0]
    );
    let modules = model
        .modules(TestView::Include, PageRequest::default())
        .unwrap();
    let app = modules
        .items
        .iter()
        .find(|node| node.path == "app/main")
        .unwrap()
        .id;
    let core = modules
        .items
        .iter()
        .find(|node| node.path == "core/middle")
        .unwrap()
        .id;
    let edges = model
        .edges(TestView::Include, PageRequest::default())
        .unwrap();
    assert_eq!(
        edges
            .items
            .iter()
            .find(|edge| edge.from == core && edge.to == app)
            .unwrap()
            .recorded,
        [1, 1]
    );
    let tree = model
        .treemap_entities(app, TestView::Include, PageRequest::default())
        .unwrap();
    assert!(tree.items.iter().any(|row| row.name == "namespace"));
}

#[test]
fn treemap_parent_type_keeps_evidence_without_double_counting_weight() {
    let (old, new, packet) = example();
    let model = load(&packet, [&snapshot(&old), &snapshot(&new)], &options());
    let modules = model
        .modules(TestView::Include, PageRequest::default())
        .unwrap();
    let schema = modules
        .items
        .iter()
        .find(|node| node.path == "schema/api")
        .unwrap()
        .id;
    let tree = model
        .treemap_entities(schema, TestView::Include, PageRequest::default())
        .unwrap();
    let en = tree.items.iter().find(|row| row.name == "enum").unwrap();
    assert!(en.contains_children);
    assert_eq!(en.recorded_body_lines, [Some(4), Some(4)]);
    assert_eq!(en.weight(TestView::Include), None);
    assert_eq!(
        tree.items
            .iter()
            .find(|row| row.name == "member")
            .unwrap()
            .weight(TestView::Include),
        Some(1)
    );
}

#[test]
fn an_entity_that_came_to_span_files_has_the_body_lines_of_all_of_them() {
    let (old, mut new, packet) = example();
    let root = new.tables[1]
        .iter_mut()
        .find(|row| row["name"] == "root")
        .unwrap()
        .as_object_mut()
        .unwrap();
    let def = root.remove("def").unwrap();
    let mut second = def.clone();
    second["file"] = json!("core/middle");
    second["body"] = json!([0, 0, 2, 1]);
    root.insert("decls".into(), json!([def, second]));
    let recorded = |new: &_| {
        let model = load(&packet, [&snapshot(&old), &snapshot(new)], &options());
        let page = PageRequest::default();
        let modules = model.modules(TestView::Include, page).unwrap();
        let app = modules
            .items
            .iter()
            .find(|row| row.path == "app/main")
            .unwrap();
        let tree = model
            .treemap_entities(app.id, TestView::Include, page)
            .unwrap();
        let root = tree.items.iter().find(|row| row.name == "root").unwrap();
        root.recorded_body_lines
    };
    let [before, after] = recorded(&new);
    assert_eq!(after, before.map(|lines| lines + 3));

    for row in &mut new.tables[1] {
        if let Some(site) = row["decls"].get_mut(1) {
            let site = site.as_object_mut().unwrap();
            site.remove("body");
            site.remove("body_src");
        }
    }
    assert_eq!(recorded(&new), [before, None]);
}

#[test]
fn module_root_rule_is_least_specific_and_invalid_profiles_are_rejected() {
    let (mut old, mut new, mut packet) = example();
    for (side, snapshot) in [("old", &mut old), ("new", &mut new)] {
        snapshot.tables[0]
            .push(json!({"path":"a/x","bytes":40,"lines":20,"sha256":fixture::DIGEST}));
        snapshot.manifest["counts"]["files"] = json!(5);
        packet.manifest[side]["counts"]["files"] = json!(5);
    }
    let (old, new) = (snapshot(&old), snapshot(&new));
    let rule = |path: &str, module: &str| ModuleRule {
        path: path.into(),
        prefix: true,
        module: module.into(),
        cluster: "root".into(),
    };
    let mut rules = DiffOptions::default();
    rules.modules.rules = vec![rule(".", "fallback"), rule("a", "specific")];
    for _ in 0..2 {
        let model = load(&packet, [&old, &new], &rules);
        let modules = model
            .modules(TestView::Include, PageRequest::default())
            .unwrap();
        let counts: Vec<_> = modules
            .items
            .iter()
            .map(|node| (&*node.path, node.recorded.files))
            .collect();
        assert_eq!(counts, [("fallback", [4, 4]), ("specific", [1, 1])]);
        rules.modules.rules.reverse();
    }
    rules.modules.rules.push(rule("a", "ambiguous"));
    let error = try_load(&packet, [&old, &new], &rules).unwrap_err();
    assert_eq!(
        (error.kind, error.file),
        (LoadErrorKind::Malformed, "diff module profile")
    );
}

#[test]
fn defined_children_inherit_test_containment() {
    let (old, mut new, mut packet) = example();
    let mut child = entity("nested", "x:function", "callable", "app/main", 9, 9);
    child["parent"] = json!("unit");
    new.tables[1].push(child);
    new.manifest["counts"]["entities"] = json!(new.tables[1].len());
    packet.manifest["new"]["counts"]["entities"] = json!(new.tables[1].len());
    packet.tables[0]
        .push(json!({"change":"added","new":"nested","name":"nested","file":"app/main"}));
    packet.manifest["counts"]["entities"]["added"] = json!(5);
    let model = load(&packet, [&snapshot(&old), &snapshot(&new)], &options());
    let rows = model
        .impact(
            ImpactKind::Internal,
            DiffFilter::default(),
            PageRequest::default(),
        )
        .unwrap();
    let nested = find_entity(&rows.items, "nested");
    assert_eq!(
        nested.new.as_ref().unwrap().test,
        Some(TestEvidence::Containment)
    );
    assert!(nested.test_only);
    let hidden = model
        .impact(
            ImpactKind::Internal,
            DiffFilter {
                tests: TestView::HideTests,
                ..DiffFilter::default()
            },
            PageRequest::default(),
        )
        .unwrap();
    assert_eq!(hidden.visibility.excluded, 2);
    let module = nested.new.as_ref().unwrap().module.unwrap();
    let tree = model
        .treemap_entities(module, TestView::HideTests, PageRequest::default())
        .unwrap();
    assert!(tree.items.iter().all(|row| row.name != "nested"));
}

#[test]
fn default_page_and_tied_portions_have_stable_order() {
    let (old, mut new, mut packet) = example();
    for i in (0..52).rev() {
        let name = format!("tie-{i:02}");
        new.tables[1].push(entity(&name, "x:function", "callable", "app/main", 4, 4));
        packet.tables[0].push(json!({"change":"added","new":name,"name":name,"file":"app/main"}));
    }
    new.manifest["counts"]["entities"] = json!(new.tables[1].len());
    packet.manifest["new"]["counts"]["entities"] = json!(new.tables[1].len());
    packet.manifest["counts"]["entities"]["added"] = json!(56);
    packet.tables[3].reverse();
    let model = load(&packet, [&snapshot(&old), &snapshot(&new)], &options());
    let first = model
        .impact(
            ImpactKind::Internal,
            DiffFilter::default(),
            PageRequest::default(),
        )
        .unwrap();
    assert_eq!(first.items.len(), 50);
    assert_eq!(first.next_offset, Some(50));
    let last = model
        .impact(
            ImpactKind::Internal,
            DiffFilter::default(),
            PageRequest {
                offset: 50,
                ..PageRequest::default()
            },
        )
        .unwrap();
    assert_eq!(last.next_offset, None);
    let ties = first
        .items
        .iter()
        .chain(&last.items)
        .filter_map(|row| match row {
            ImpactRow::Entity(row) => row
                .new
                .as_ref()
                .map(|side| side.name.as_str())
                .filter(|name| name.starts_with("tie-")),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        ties,
        (0..52).map(|i| format!("tie-{i:02}")).collect::<Vec<_>>()
    );
    let candidates = model
        .impact(
            ImpactKind::RenameCandidates,
            DiffFilter::default(),
            PageRequest {
                limit: 1,
                offset: 0,
            },
        )
        .unwrap();
    let ImpactRow::Candidate(row) = candidates.items[0] else {
        panic!("candidate not projected")
    };
    assert_eq!(row.row.rank, 1);
    assert_eq!(candidates.next_offset, Some(1));
}

#[test]
fn diff_reader_rejects_crlf_and_record_size_at_the_line() {
    let (_, _, packet) = example();
    let manifest = serde_json::to_vec(&packet.manifest).unwrap();
    let bytes = jsonl(&packet.tables[0][..1]);
    let mut crlf = bytes[..bytes.len() - 1].to_vec();
    crlf.extend(b"\r\n");
    for (limit, data, kind) in [
        (
            Limits::default().record_bytes,
            crlf.as_slice(),
            LoadErrorKind::Malformed,
        ),
        (bytes.len() - 2, bytes.as_slice(), LoadErrorKind::Limit),
    ] {
        let mut builder = DiffBuilder::begin(
            &manifest,
            Limits {
                record_bytes: limit,
                ..Limits::default()
            },
        )
        .unwrap();
        let error = builder.read_table(DiffTable::Entities, data).unwrap_err();
        assert_eq!(
            (error.kind, error.file, error.line),
            (kind, "entities.jsonl", Some(1))
        );
    }
}

#[test]
fn nearby_gap_includes_two_lines_and_excludes_three() {
    let (old, mut new, mut packet) = example();
    for line in [0, 4, 5] {
        new.tables[6].push(json!({"gap":"unattributed-references","file":"schema/api",
            "range":[line,0,line,1],"src":"scip:test"}));
    }
    new.manifest["counts"]["gaps"] = json!(4);
    packet.manifest["new"]["counts"]["gaps"] = json!(4);
    packet.manifest["new"]["gaps"]["unattributed-references"] = json!(4);
    let model = load(&packet, [&snapshot(&old), &snapshot(&new)], &options());
    let rows = model
        .impact(
            ImpactKind::PublicSurface,
            DiffFilter::default(),
            PageRequest::default(),
        )
        .unwrap();
    let member = find_entity(&rows.items, "member").new.as_ref().unwrap();
    let mut nearby = member
        .observations
        .iter()
        .filter_map(|o| match o {
            Observation::NearbyGap { range, .. } => Some(range.start().0),
            _ => None,
        })
        .collect::<Vec<_>>();
    nearby.sort_unstable();
    assert_eq!(nearby, [0, 2, 4]);
    assert_eq!(model.coverage(TestView::Include).new.selected_gap_rows, 4);
}

#[test]
fn candidate_competition_and_an_absent_runner_are_distinct() {
    let (mut old, mut new, mut packet) = example();
    let mut rival_entity = entity("rival", "x:function", "callable", "app/main", 17, 18);
    rival_entity["test"] = json!("cfg");
    old.tables[1].push(rival_entity);
    new.tables[1]
        .iter_mut()
        .find(|row| row["key"] == "arrive")
        .unwrap()["test"] = json!("cfg");
    old.manifest["counts"]["entities"] = json!(old.tables[1].len());
    packet.manifest["old"]["counts"]["entities"] = json!(old.tables[1].len());
    packet.tables[0]
        .push(json!({"change":"removed","old":"rival","name":"rival","file":"app/main"}));
    packet.manifest["counts"]["entities"]["removed"] = json!(2);
    let mut rival = packet.tables[3][0].clone();
    rival["old"] = json!("rival");
    rival["score"] = json!(500_000);
    packet.tables[3].push(rival);
    packet.manifest["counts"]["candidates"] = json!(3);
    let model = load(&packet, [&snapshot(&old), &snapshot(&new)], &options());
    let rows = model
        .impact(
            ImpactKind::RenameCandidates,
            DiffFilter::default(),
            PageRequest::default(),
        )
        .unwrap();
    let contender = rows
        .items
        .iter()
        .find_map(|row| match row {
            ImpactRow::Candidate(row) if row.row.old == "rival" => Some(*row),
            _ => None,
        })
        .unwrap();
    assert_eq!(contender.next_margin, None);
    assert_eq!(
        contender.held,
        [
            CandidateHold::CompetingOld,
            CandidateHold::NoRecordedRunnerUp
        ]
    );
    let peers = model
        .candidate_competitors(contender.id, PageRequest::default())
        .unwrap();
    assert_eq!(peers.items[0].old_entity_key, "vanish");
    assert_eq!(peers.visibility.matching, 1);
    let filtered = |tests, exclude_held_candidates| {
        model
            .impact(
                ImpactKind::RenameCandidates,
                DiffFilter {
                    tests,
                    exclude_held_candidates,
                    ..DiffFilter::default()
                },
                PageRequest::default(),
            )
            .unwrap()
    };
    let hidden = filtered(TestView::HideTests, false);
    assert_eq!(
        (hidden.visibility.test_only, hidden.visibility.excluded),
        (1, 1)
    );
    assert!(
        hidden
            .items
            .iter()
            .all(|row| !matches!(row, ImpactRow::Candidate(c) if c.row.old == "rival"))
    );
    let both = filtered(TestView::HideTests, true);
    assert_eq!(
        (both.visibility.held_candidates, both.visibility.excluded),
        (3, 3)
    );
    assert_eq!(both.items, []);
}

#[test]
fn candidate_alternatives_start_with_the_same_old_definition() {
    let (old, new, packet) = example();
    let model = load(&packet, [&snapshot(&old), &snapshot(&new)], &options());
    let leading = model
        .impact(
            ImpactKind::RenameCandidates,
            DiffFilter::default(),
            PageRequest::default(),
        )
        .unwrap()
        .items
        .into_iter()
        .find_map(|row| match row {
            ImpactRow::Candidate(candidate)
                if candidate.row.old == "vanish" && candidate.row.rank == 1 =>
            {
                Some(candidate.id)
            }
            _ => None,
        })
        .unwrap();
    let peers = model
        .candidate_competitors(leading, PageRequest::default())
        .unwrap();
    assert_eq!(
        (
            peers.items[0].old_entity_key,
            peers.items[0].new_name,
            peers.items[0].rank
        ),
        ("vanish", "alt", 2),
    );
}

#[test]
fn unprojectable_package_identity_retains_recorded_totals() {
    let (mut old, mut new, mut packet) = example();
    for (side, snapshot) in [("old", &mut old), ("new", &mut new)] {
        snapshot.tables[2].push(
            json!({"key":"opaque","symbol":"scip-test cargo opaque 1 Module#",
            "package":{"manager":"cargo","name":"opaque","version":"1"},"src":"scip:test"}),
        );
        snapshot.tables[4].push(json!({"from":"root","to":"opaque","rel":"ref","roles":[],
            "sites":[["app/main",4,0,4,1]],"src":"core:reference-in-body"}));
        for (table, index) in [("relations", 4), ("externals", 2)] {
            snapshot.manifest["counts"][table] = json!(snapshot.tables[index].len());
            packet.manifest[side]["counts"][table] = json!(snapshot.tables[index].len());
        }
    }
    let model = load(&packet, [&snapshot(&old), &snapshot(&new)], &options());
    let full = model.overview(TestView::Include);
    assert_eq!(full.selected_packages, Some(full.recorded_packages));
    assert_eq!(model.overview(TestView::HideTests).selected_packages, None);
}
