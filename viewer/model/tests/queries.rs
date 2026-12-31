use std::path::Path;

use gosanja_core::write::SnapshotFiles;
use gosanja_schema::snapshot::{EntityRow, GapKind, Layer, LayerState, Rel, TargetRow};
use gosanja_viewer_model::{
    CoverageStatus, Direction, FileSelection, GapSelection, Limits, PageRequest, RelationSelection,
    SnapshotBuilder, SnapshotModel, Table,
};

fn projection_coverage_model(rows_present: bool, build_present: bool) -> SnapshotModel {
    let build = if build_present { "present" } else { "absent" };
    let digest = "0".repeat(64);
    let (files, entities, externals, relations, syntax, gaps) = if rows_present {
        (
            vec![
                serde_json::json!({"path":"caller.rs","bytes":10,"lines":1,"sha256":digest}),
                serde_json::json!({"path":"other.rs","bytes":10,"lines":1,"sha256":digest}),
            ],
            vec![
                serde_json::json!({"key":"g","symbol":"group","group":true,"name":"group","src":"fixture"}),
                serde_json::json!({"key":"h","symbol":"other-group","group":true,"name":"other-group","src":"fixture"}),
                serde_json::json!({"key":"caller","symbol":"group","member_of":"g","name":"caller","role":"callable","def":{"file":"caller.rs","name":[0,0,0,1]},"src":"fixture"}),
                serde_json::json!({"key":"other","symbol":"other-group","member_of":"h","name":"other","role":"callable","def":{"file":"other.rs","name":[0,0,0,1]},"src":"fixture"}),
                serde_json::json!({"key":"merged","symbol":"merged","parent":"caller","name":"merged","role":"callable","decls":[{"file":"caller.rs","name":[0,2,0,3]},{"file":"other.rs","name":[0,2,0,3]}],"src":"fixture"}),
            ],
            vec![
                serde_json::json!({"key":"external","symbol":"external","package":{"manager":"test","name":"external-package","version":"1"},"src":"fixture"}),
            ],
            vec![
                serde_json::json!({"from":"caller","to":"external","rel":"call","mechanism":"static","resolution":"direct","evidence":[{"file":"caller.rs","line":0,"col":3}],"src":"fixture"}),
                serde_json::json!({"from":"other","to":"external","rel":"call","mechanism":"static","resolution":"direct","evidence":[],"src":"fixture"}),
            ],
            vec![
                serde_json::json!({"key":"caller","outline":[{"k":"opaque","range":[0,3,0,4]}],"src":"fixture"}),
            ],
            vec![
                serde_json::json!({"gap":"symbol-collision","keys":["g","caller"],"src":"fixture"}),
                serde_json::json!({"gap":"symbol-collision","keys":["h","other"],"src":"fixture"}),
                serde_json::json!({"gap":"opaque-region","file":"caller.rs","range":[0,3,0,4],"keys":["caller"],"src":"fixture"}),
                serde_json::json!({"gap":"opaque-region","file":"other.rs","range":[0,3,0,4],"keys":["other"],"src":"fixture"}),
            ],
        )
    } else {
        (vec![], vec![], vec![], vec![], vec![], vec![])
    };
    let targets = if rows_present && build_present {
        vec![
            serde_json::json!({"key":"target","scope":".","kind":"bin","name":"target","src":"fixture"}),
        ]
    } else {
        vec![]
    };
    let mut manifest = serde_json::json!({
        "format":"gosanja-snapshot","schema":"0.9","tool":{"name":"fixture","version":"1"},
        "project":{"name":"projection coverage"},"scopes":[{"path":".","indexers":[],
           "layers":{"base":"failed","syntax":"failed","calls":"failed","build":build},"builds":[]}],
        "counts":{"files":files.len(),"entities":entities.len(),"externals":externals.len(),
            "targets":targets.len(),"relations":relations.len(),"syntax":syntax.len(),"gaps":gaps.len(),"dropped_local_references":0}
    });
    if build_present {
        manifest["scopes"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "path":"unavailable", "indexers":[], "builds":[],
                "layers":{"base":"failed","syntax":"failed","calls":"failed","build":"absent"}
            }));
    }
    let mut loader =
        SnapshotBuilder::begin(&serde_json::to_vec(&manifest).unwrap(), Limits::default()).unwrap();
    for (table, rows) in Table::ALL
        .into_iter()
        .zip([files, entities, externals, targets, relations, syntax, gaps])
    {
        let mut bytes = Vec::new();
        for row in rows {
            serde_json::to_writer(&mut bytes, &row).unwrap();
            bytes.push(b'\n');
        }
        loader.read_table(table, &bytes).unwrap();
    }
    loader.finish().unwrap()
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the matrix keeps each projection's positive and empty cases together"
)]
fn every_projection_returns_partial_when_it_has_evidence_and_unavailable_without_it() {
    use gosanja_schema::snapshot::Package;
    let full = projection_coverage_model(true, false);
    let empty = projection_coverage_model(false, false);
    let request = PageRequest::default();
    let files = FileSelection::default();
    let outgoing = RelationSelection {
        direction: Direction::Outgoing,
        kind: Some(Rel::Call),
        scope: None,
    };
    let with_sites = full
        .relationships("caller", outgoing, request)
        .unwrap()
        .items[0]
        .id;
    let without_sites = full
        .relationships("other", outgoing, request)
        .unwrap()
        .items[0]
        .id;
    let package = Package {
        manager: "test".into(),
        name: "external-package".into(),
        version: "1".into(),
    };
    for (name, positive, absent) in [
        (
            "files",
            full.files(files, request).unwrap().coverage.status,
            empty.files(files, request).unwrap().coverage.status,
        ),
        (
            "file_children",
            full.file_children(".", files, request)
                .unwrap()
                .coverage
                .status,
            full.file_children("absent", files, request)
                .unwrap()
                .coverage
                .status,
        ),
        (
            "entity",
            full.entity("caller").coverage.status,
            full.entity("absent").coverage.status,
        ),
        (
            "entity syntax",
            full.entity("caller").detail.unwrap().syntax_coverage.status,
            full.entity("other").detail.unwrap().syntax_coverage.status,
        ),
        (
            "children",
            full.children(Some("caller"), files, request)
                .unwrap()
                .coverage
                .status,
            full.children(Some("other"), files, request)
                .unwrap()
                .coverage
                .status,
        ),
        (
            "collision_members",
            full.collision_members("g", request)
                .unwrap()
                .coverage
                .status,
            full.collision_members("merged", request)
                .unwrap()
                .coverage
                .status,
        ),
        (
            "declarations",
            full.declarations("merged", request)
                .unwrap()
                .coverage
                .status,
            full.declarations("caller", request)
                .unwrap()
                .coverage
                .status,
        ),
        (
            "outline",
            full.outline("caller", &[], request)
                .unwrap()
                .nodes
                .coverage
                .status,
            full.outline("other", &[], request)
                .unwrap()
                .nodes
                .coverage
                .status,
        ),
        (
            "search",
            full.search("caller", request).unwrap().coverage.status,
            full.search("absent", request).unwrap().coverage.status,
        ),
        (
            "relationship_sites",
            full.relationship_sites(with_sites, request)
                .unwrap()
                .coverage
                .status,
            full.relationship_sites(without_sites, request)
                .unwrap()
                .coverage
                .status,
        ),
        (
            "external_packages",
            full.external_packages(request).unwrap().coverage.status,
            empty.external_packages(request).unwrap().coverage.status,
        ),
        (
            "external_usages",
            full.external_usages(&package, Some(Rel::Call), None, request)
                .unwrap()
                .coverage
                .status,
            empty
                .external_usages(&package, Some(Rel::Call), None, request)
                .unwrap()
                .coverage
                .status,
        ),
    ] {
        assert_eq!(positive, CoverageStatus::Partial, "{name} with evidence");
        assert_eq!(
            absent,
            CoverageStatus::Unavailable,
            "{name} without evidence"
        );
    }
    // A recorded target proves its own build layer is present. The other scope is unavailable.
    let with_targets = projection_coverage_model(true, true);
    let targets = with_targets.targets(request).unwrap();
    assert_eq!(targets.items[0].name, "target");
    assert_eq!(targets.coverage.status, CoverageStatus::Partial);
    assert_eq!(
        empty.targets(request).unwrap().coverage.status,
        CoverageStatus::Unavailable
    );
    assert_eq!(
        gosanja_viewer_model::QueryError::InvalidLimit.to_string(),
        "limit must be between 1 and 200"
    );
}

#[test]
fn containment_reports_missing_test_classification_for_its_scope() {
    use gosanja_viewer_model::CoverageIssue;
    let snapshot = projection_coverage_model(true, false);
    let selection = FileSelection {
        hide_tests: true,
        ..FileSelection::default()
    };
    let page = snapshot
        .children(Some("caller"), selection, PageRequest::default())
        .unwrap();
    assert_eq!(page.items[0].name, "merged");
    for (layer, expected_state) in [
        (Layer::Build, LayerState::Absent),
        (Layer::Syntax, LayerState::Failed),
    ] {
        assert!(page.coverage.issues.iter().any(|issue| matches!(issue,
            CoverageIssue::TestEvidenceUnavailable {scope:".",layer: found, state}
            if *found == layer && *state == expected_state
        )));
    }
}

#[test]
fn entity_related_projections_expose_only_gap_evidence_for_their_entity() {
    use gosanja_viewer_model::CoverageIssue;
    let snapshot = projection_coverage_model(true, false);
    let request = PageRequest::default();
    let edge = snapshot
        .relationships(
            "caller",
            RelationSelection {
                direction: Direction::Outgoing,
                kind: Some(Rel::Call),
                scope: None,
            },
            request,
        )
        .unwrap()
        .items[0]
        .id;
    for (query, coverage, expected) in [
        ("entity", snapshot.entity("caller").coverage, "caller"),
        (
            "collision members",
            snapshot.collision_members("g", request).unwrap().coverage,
            "caller",
        ),
        (
            "declarations",
            snapshot.declarations("caller", request).unwrap().coverage,
            "caller",
        ),
        (
            "outline",
            snapshot
                .outline("caller", &[], request)
                .unwrap()
                .nodes
                .coverage,
            "caller",
        ),
        (
            "relationship sites",
            snapshot.relationship_sites(edge, request).unwrap().coverage,
            "caller",
        ),
    ] {
        let [issue] = coverage.issues.as_slice() else {
            panic!("{query} must expose just its associated gap");
        };
        let gap = match issue {
            CoverageIssue::Gap { row, .. } | CoverageIssue::Advisory(row) => row,
            CoverageIssue::TestEvidenceUnavailable { .. } => {
                panic!("{query} returned test evidence")
            }
        };
        assert!(
            gap.keys.iter().flatten().any(|key| key == expected),
            "{query}"
        );
    }
}

fn fixture(name: &str) -> SnapshotFiles {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
        .join("expected");
    SnapshotFiles::read(&path)
}

fn model(name: &str) -> SnapshotModel {
    model_from_files(&fixture(name))
}

/// A fixture's snapshot with a manifest that says the calls layer is absent.
fn without_calls_layer(name: &str) -> SnapshotModel {
    let mut files = fixture(name);
    let mut manifest: gosanja_schema::snapshot::Manifest =
        serde_json::from_slice(files.manifest.as_deref().unwrap()).unwrap();
    for scope in &mut manifest.scopes {
        scope.layers.calls = LayerState::Absent;
    }
    files.manifest = Some(serde_json::to_vec(&manifest).unwrap());
    model_from_files(&files)
}

fn model_from_files(files: &SnapshotFiles) -> SnapshotModel {
    let mut build =
        SnapshotBuilder::begin(files.manifest.as_deref().unwrap(), Limits::default()).unwrap();
    for table in Table::ALL {
        let bytes = files
            .named()
            .into_iter()
            .find_map(|(name, bytes)| (name == table.file_name()).then_some(bytes).flatten())
            .unwrap();
        build.read_table(table, bytes).unwrap();
    }
    build.finish().unwrap()
}

#[test]
fn containment_reports_gaps_in_child_files_of_a_parent() {
    let mut files = fixture("rust-targets");
    let mut manifest: gosanja_schema::snapshot::Manifest =
        serde_json::from_slice(files.manifest.as_deref().unwrap()).unwrap();
    manifest.counts.gaps += 1;
    files.gaps.as_mut().unwrap().extend_from_slice(
        b"{\"gap\":\"source-unavailable\",\"file\":\"src/a/child.rs\",\"src\":\"scip:fixture\"}\n",
    );
    files.manifest = Some(serde_json::to_vec(&manifest).unwrap());
    let snapshot = model_from_files(&files);
    let result = snapshot.search("a", PageRequest::default()).unwrap();
    let EntityRow { key, .. } = result
        .items
        .iter()
        .find(|row| {
            row.def
                .as_ref()
                .is_some_and(|definition| definition.file == "src/a.rs")
        })
        .unwrap();
    let children = snapshot
        .children(Some(key), FileSelection::default(), PageRequest::default())
        .unwrap();
    assert!(children.items.iter().any(|row| row.name == "child"));
    assert_eq!(children.coverage.status, CoverageStatus::Partial);
    assert!(children.coverage.issues.iter().any(|issue| matches!(issue,
        gosanja_viewer_model::CoverageIssue::Gap { row, .. } if row.file.as_deref() == Some("src/a/child.rs")
    )));
}

#[test]
fn valid_snapshot_files_outside_all_scopes_remain_browseable() {
    use gosanja_viewer_model::{FileNode, FileScope};
    let mut files = fixture("rust-basic");
    let mut manifest: gosanja_schema::snapshot::Manifest =
        serde_json::from_slice(files.manifest.as_deref().unwrap()).unwrap();
    manifest.scopes[0].path = "parts/a".into();
    let mut second = manifest.scopes[0].clone();
    second.path = "parts/b".into();
    manifest.scopes.push(second);
    manifest.counts.gaps += 1;
    files.gaps.as_mut().unwrap().extend_from_slice(
        b"{\"gap\":\"source-unavailable\",\"file\":\"src/missing.rs\",\"src\":\"scip:rust-analyzer\"}\n",
    );
    files.manifest = Some(serde_json::to_vec(&manifest).unwrap());
    assert_eq!(gosanja_core::validate::validate(&files, None).unwrap(), []);
    let model = model_from_files(&files);
    assert_eq!(
        model.scope_of_file("src/lib.rs"),
        Some(FileScope::OutsideScopes)
    );
    assert_eq!(model.scope_of_file("not-recorded.rs"), None);
    assert_eq!(
        model.scope_of_file("src/missing.rs"),
        Some(FileScope::OutsideScopes)
    );
    assert_eq!(
        model
            .files(FileSelection::default(), PageRequest::default())
            .unwrap()
            .items
            .len(),
        2
    );
    let root = model
        .file_children(".", FileSelection::default(), PageRequest::default())
        .unwrap();
    assert_eq!(root.items, [FileNode::Directory("src")]);
    let scoped = model
        .file_children(
            ".",
            FileSelection {
                scope: Some("parts/a"),
                ..FileSelection::default()
            },
            PageRequest::default(),
        )
        .unwrap();
    assert_eq!(scoped.items, []);
}

#[test]
fn relationship_sites_mark_imports_after_normalizing_input_order() {
    use gosanja_viewer_model::RelationSite;
    let mut files = fixture("go-flow");
    let rows = files.relations.as_mut().unwrap();
    let line_end = rows.iter().position(|byte| *byte == b'\n').unwrap();
    let mut relation: gosanja_schema::snapshot::RelationRow =
        serde_json::from_slice(&rows[..line_end]).unwrap();
    let site = |col| {
        gosanja_schema::position::Site::new(
            "meter/meter.go",
            gosanja_schema::position::Range::new(20, col, 20, col + 1),
        )
    };
    relation.roles = Some(vec![gosanja_schema::snapshot::RefRole::Import]);
    relation.sites = Some(vec![site(12), site(16), site(8)]);
    relation.syntax_import_sites = Some(vec![site(16), site(8)]);
    drop(rows.splice(..line_end, serde_json::to_vec(&relation).unwrap()));
    let snapshot = model_from_files(&files);
    let relationships = snapshot
        .relationships(
            &relation.from,
            RelationSelection {
                direction: Direction::Outgoing,
                kind: Some(Rel::Ref),
                scope: None,
            },
            PageRequest::default(),
        )
        .unwrap();
    let selected = relationships
        .items
        .iter()
        .find(|edge| edge.to == relation.to)
        .unwrap();
    let page = snapshot
        .relationship_sites(selected.id, PageRequest::default())
        .unwrap();
    let flags: Vec<_> = page
        .items
        .iter()
        .filter_map(|row| match row {
            RelationSite::Site {
                site,
                syntax_import,
            } => Some((site.range().start().1, *syntax_import)),
            RelationSite::Evidence(_) => None,
        })
        .collect();
    assert_eq!(flags, [(8, true), (12, false), (16, true)]);
}

#[test]
fn partial_calls_preserve_syntax_observations_when_calls_layer_is_absent() {
    let snapshot = without_calls_layer("go-flow");
    let EntityRow { key, .. } = snapshot
        .search("TestPublicCalls", PageRequest::default())
        .unwrap()
        .items[0];
    for direction in [Direction::Incoming, Direction::Outgoing] {
        let calls = snapshot
            .relationships(
                key,
                RelationSelection {
                    direction,
                    kind: Some(Rel::Call),
                    scope: None,
                },
                PageRequest::default(),
            )
            .unwrap();
        if direction == Direction::Outgoing {
            assert!(calls.items.iter().all(|call| call.kind == Rel::Call));
            assert!(
                calls
                    .items
                    .iter()
                    .any(|call| call.to.ends_with("Errorf()."))
            );
            assert_eq!(calls.coverage.status, CoverageStatus::Partial);
        } else {
            assert!(matches!(calls.items.as_slice(), []));
            assert_eq!(calls.coverage.status, CoverageStatus::Unavailable);
        }
    }
}

#[test]
fn groups_resolve_their_members_without_changing_containment() {
    let snapshot = model("ts-flow");
    let matches = snapshot.search("Shape", PageRequest::default()).unwrap();
    let EntityRow { key, .. } = matches.items.iter().find(|row| row.group).unwrap();
    let members = snapshot
        .collision_members(key, PageRequest::default())
        .unwrap();
    assert_eq!(members.items.len(), 2);
    assert!(
        members
            .items
            .iter()
            .all(|row| row.member_of.as_ref() == Some(key))
    );
    assert_eq!(
        snapshot.source_candidates(key).unwrap().len(),
        members.items.len()
    );
    let lookup = snapshot.entity("missing");
    assert!(lookup.detail.is_none());
    assert!(
        lookup
            .coverage
            .layers
            .iter()
            .any(|entry| entry.layer == Layer::Base)
    );
}

#[test]
fn exact_external_package_usages_and_sites() {
    let snapshot = model("go-flow");
    let packages = snapshot.external_packages(PageRequest::default()).unwrap();
    assert_eq!(packages.items.len(), 2);
    let package = packages.items[0];
    assert_eq!(
        (
            &*package.package.manager,
            &*package.package.name,
            package.symbols
        ),
        ("gomod", "github.com/golang/go/src", 6)
    );
    assert_eq!(packages.items[1].package.name, "golang.org/x/mod");
    assert_eq!(packages.items[1].symbols, 2);
    let usages = snapshot
        .external_usages(
            package.package,
            Some(Rel::Ref),
            None,
            PageRequest::default(),
        )
        .unwrap();
    let errorf = usages
        .items
        .iter()
        .find(|row| row.to.ends_with("Errorf()."))
        .unwrap();
    let direct = snapshot
        .relationships(
            errorf.to,
            RelationSelection {
                direction: Direction::Incoming,
                kind: Some(Rel::Ref),
                scope: None,
            },
            PageRequest::default(),
        )
        .unwrap();
    assert!(matches!(direct.items.as_slice(), [_, _, ..]));
    assert!(direct.items.iter().all(|row| row.to == errorf.to));
    let sites = snapshot
        .relationship_sites(errorf.id, PageRequest::default())
        .unwrap();
    assert!(sites.items.iter().any(|observation| matches!(observation,
        gosanja_viewer_model::RelationSite::Site { site, .. } if site.file().ends_with("_test.go")
    )));
    let mut other = package.package.clone();
    other.version.push_str("-other");
    assert!(matches!(
        snapshot
            .external_usages(&other, Some(Rel::Ref), None, PageRequest::default())
            .unwrap()
            .items
            .as_slice(),
        []
    ));
}

#[test]
fn outline_distinguishes_absent_from_recorded_and_preserves_order() {
    let snapshot = model("go-flow");
    let [get] = snapshot
        .search("Get", PageRequest::default())
        .unwrap()
        .items
        .try_into()
        .unwrap();
    let EntityRow { key, .. } = get;
    let outline = snapshot.outline(key, &[], PageRequest::default()).unwrap();
    assert!(outline.recorded);
    assert_eq!(outline.nodes.items[0].detail.as_deref(), Some("return"));
    let box_result = snapshot.search("Box", PageRequest::default()).unwrap();
    let EntityRow { key, .. } = box_result.items[0];
    assert!(
        !snapshot
            .outline(key, &[], PageRequest::default())
            .unwrap()
            .recorded
    );
}

fn two_scope_model() -> SnapshotModel {
    let manifest = br#"{"format":"gosanja-snapshot","schema":"0.9","tool":{"name":"fixture","version":"1"},"project":{"name":"scope fixture"},"scopes":[{"path":".","indexers":[],"layers":{"base":"present","syntax":"absent","calls":"absent","build":"absent"},"builds":[]},{"path":"nested","indexers":[],"layers":{"base":"present","syntax":"absent","calls":"failed","build":"absent"},"builds":[]}],"counts":{"files":2,"entities":4,"externals":0,"relations":1,"syntax":0,"gaps":2,"targets":0,"dropped_local_references":0}}"#;
    let digest = "0".repeat(64);
    let files = format!(
        "{{\"path\":\"root.rs\",\"bytes\":10,\"lines\":1,\"sha256\":\"{digest}\"}}\n{{\"path\":\"nested/src.rs\",\"bytes\":10,\"lines\":1,\"sha256\":\"{digest}\"}}\n"
    );
    let entities = concat!(
        r#"{"key":"root","symbol":"root","role":"callable","name":"root","def":{"file":"root.rs","name":[0,0,0,1]},"src":"scip:fixture"}"#,
        "\n",
        r#"{"key":"nested","symbol":"nested","parent":"root","role":"callable","name":"nested","def":{"file":"nested/src.rs","name":[0,0,0,1]},"src":"scip:fixture"}"#,
        "\n",
        r#"{"key":"virtual","symbol":"virtual","virtual":true,"role":"container","name":"virtual","src":"fixture"}"#,
        "\n",
        r#"{"key":"leaf","symbol":"leaf","parent":"virtual","role":"callable","name":"leaf","def":{"file":"root.rs","name":[0,1,0,2]},"src":"scip:fixture"}"#,
        "\n",
    );
    let relations = "{\"from\":\"nested\",\"to\":\"root\",\"rel\":\"ref\",\"sites\":[[\"nested/src.rs\",0,2,0,3]],\"src\":\"core:reference-in-body\"}\n";
    let gaps = concat!(
        r#"{"gap":"document-outside-root","count":1,"src":"scip:fixture"}"#,
        "\n",
        r#"{"gap":"source-unavailable","file":"nested/unavailable.rs","src":"scip:fixture"}"#,
        "\n",
    );
    let mut builder = SnapshotBuilder::begin(manifest, Limits::default()).unwrap();
    for (table, bytes) in [
        (Table::Files, files.as_bytes()),
        (Table::Entities, entities.as_bytes()),
        (Table::Externals, &[]),
        (Table::Targets, &[]),
        (Table::Relations, relations.as_bytes()),
        (Table::Syntax, &[]),
        (Table::Gaps, gaps.as_bytes()),
    ] {
        builder.read_table(table, bytes).unwrap();
    }
    builder.finish().unwrap()
}

#[test]
fn scope_uncertainty_and_missing_test_evidence_survive_filters() {
    let snapshot = two_scope_model();
    for (scope, expected_path) in [(".", "root.rs"), ("nested", "nested/src.rs")] {
        let result = snapshot
            .files(
                FileSelection {
                    scope: Some(scope),
                    hide_tests: true,
                    ..FileSelection::default()
                },
                PageRequest::default(),
            )
            .unwrap();
        let [row] = result.items.as_slice() else {
            panic!("one unmarked file is retained");
        };
        assert_eq!(row.path, expected_path);
        assert_eq!(result.coverage.status, CoverageStatus::Partial);
        assert!(result.coverage.issues.iter().any(|issue| matches!(issue,
            gosanja_viewer_model::CoverageIssue::Gap { row, scope: None } if row.gap == GapKind::DocumentOutsideRoot
        )));
        assert!(result.coverage.issues.iter().any(|issue| matches!(issue,
            gosanja_viewer_model::CoverageIssue::TestEvidenceUnavailable { scope: found, layer: Layer::Build, state: LayerState::Absent } if *found == scope
        )));
    }
}

#[test]
fn source_scopes_control_incoming_edges_and_file_tree_paths() {
    let snapshot = two_scope_model();
    let incoming = snapshot
        .relationships(
            "root",
            RelationSelection {
                direction: Direction::Incoming,
                kind: Some(Rel::Ref),
                scope: None,
            },
            PageRequest::default(),
        )
        .unwrap();
    assert_eq!(incoming.items[0].from, "nested");
    assert!(incoming.coverage.issues.iter().any(|issue| matches!(issue,
        gosanja_viewer_model::CoverageIssue::Gap { row, .. } if row.file.as_deref() == Some("nested/unavailable.rs")
    )));
    let outgoing = snapshot
        .relationships(
            "nested",
            RelationSelection {
                direction: Direction::Outgoing,
                kind: Some(Rel::Ref),
                scope: None,
            },
            PageRequest::default(),
        )
        .unwrap();
    assert!(outgoing.coverage.issues.iter().all(|issue| !matches!(issue,
        gosanja_viewer_model::CoverageIssue::Gap { row, .. } if row.file.as_deref() == Some("nested/unavailable.rs")
    )));
    assert_eq!(
        incoming
            .coverage
            .layers
            .iter()
            .map(|entry| entry.scope)
            .collect::<Vec<_>>(),
        [".", "nested"]
    );
    for (scope, count) in [(".", 0), ("nested", 1)] {
        for direction in [Direction::Incoming, Direction::Outgoing] {
            let key = if direction == Direction::Incoming {
                "root"
            } else {
                "nested"
            };
            let page = snapshot
                .relationships(
                    key,
                    RelationSelection {
                        direction,
                        kind: Some(Rel::Ref),
                        scope: Some(scope),
                    },
                    PageRequest::default(),
                )
                .unwrap();
            assert_eq!(page.items.len(), count, "{scope}, {direction:?}");
            assert_eq!(
                page.coverage.layers.is_empty(),
                scope == "." && direction == Direction::Outgoing
            );
        }
    }
    assert_eq!(snapshot.entity("nested").coverage.layers[0].scope, "nested");
    assert_eq!(
        snapshot
            .entity("root")
            .coverage
            .layers
            .iter()
            .map(|entry| entry.scope)
            .collect::<Vec<_>>(),
        ["."]
    );
    assert_eq!(
        snapshot
            .children(
                None,
                FileSelection {
                    scope: Some("nested"),
                    ..FileSelection::default()
                },
                PageRequest::default()
            )
            .unwrap()
            .items
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        ["root"]
    );
}

#[test]
fn file_tree_preserves_gap_only_paths_and_limits_file_gaps_to_the_directory() {
    let snapshot = two_scope_model();
    let root = snapshot
        .file_children("", FileSelection::default(), PageRequest::default())
        .unwrap();
    assert!(matches!(
        root.items.as_slice(),
        [gosanja_viewer_model::FileNode::Directory("nested"), gosanja_viewer_model::FileNode::File(file)]
        if file.path == "root.rs"
    ));
    let tree = snapshot
        .file_children("nested", FileSelection::default(), PageRequest::default())
        .unwrap();
    assert!(
        tree.items
            .contains(&gosanja_viewer_model::FileNode::GapOnly(
                "nested/unavailable.rs"
            ))
    );
    assert_eq!(
        snapshot.source("nested/unavailable.rs", b"").unwrap_err(),
        gosanja_viewer_model::SourceError::MissingDigest
    );
    let other = snapshot
        .file_children("separate", FileSelection::default(), PageRequest::default())
        .unwrap();
    assert!(other.coverage.issues.iter().all(|issue| !matches!(issue,
        gosanja_viewer_model::CoverageIssue::Gap { row, .. } if row.file.as_deref() == Some("nested/unavailable.rs")
    )));
}

#[test]
fn gap_lookup_uses_recorded_entity_keys_and_source_scopes() {
    let snapshot = two_scope_model();
    for (scope, kinds) in [
        (".", vec![GapKind::DocumentOutsideRoot]),
        (
            "nested",
            vec![GapKind::DocumentOutsideRoot, GapKind::SourceUnavailable],
        ),
    ] {
        let page = snapshot
            .gaps(
                GapSelection {
                    scope: Some(scope),
                    ..GapSelection::default()
                },
                PageRequest::default(),
            )
            .unwrap();
        let observed: Vec<_> = page.items.iter().map(|gap| gap.gap).collect();
        assert_eq!(observed.len(), kinds.len());
        assert!(kinds.iter().all(|kind| observed.contains(kind)));
    }
    let snapshot = model("rust-targets");
    let search = snapshot.search("holder", PageRequest::default()).unwrap();
    let EntityRow { key, .. } = search.items[0];
    let page = snapshot
        .gaps(
            GapSelection {
                entity: Some(key),
                ..GapSelection::default()
            },
            PageRequest::default(),
        )
        .unwrap();
    assert!(
        matches!(page.items.as_slice(), [gap] if gap.gap == GapKind::OpaqueRegion && gap.file.as_deref() == Some("src/lib.rs"))
    );
}

#[test]
fn search_containment_and_offsets_preserve_recorded_identity() {
    let snapshot = model("go-flow");
    let results = snapshot.search("Box", PageRequest::default()).unwrap();
    let EntityRow {
        key, parent, name, ..
    } = results.items[0];
    assert_eq!(name, "Box");
    for needle in [key.as_str(), results.items[0].symbol.as_deref().unwrap()] {
        assert_eq!(
            snapshot
                .search(needle, PageRequest::default())
                .unwrap()
                .items,
            [results.items[0]]
        );
    }
    assert!(
        snapshot
            .children(
                parent.as_deref(),
                FileSelection::default(),
                PageRequest::default()
            )
            .unwrap()
            .items
            .iter()
            .any(|row| row.name == "Box")
    );
    assert_eq!(
        snapshot
            .entity(key)
            .detail
            .unwrap()
            .row
            .def
            .as_ref()
            .unwrap()
            .file,
        "meter/meter.go"
    );
    let all = snapshot.search("e", PageRequest::default()).unwrap();
    let mut walk = Vec::new();
    let mut offset = 0;
    loop {
        let page = snapshot
            .search("e", PageRequest { offset, limit: 3 })
            .unwrap();
        walk.extend(page.items);
        let Some(next) = page.next_offset else { break };
        assert!(next > offset, "a continuation must advance the offset");
        offset = next;
    }
    assert_eq!(walk, all.items);
    let empty = snapshot
        .search(
            "e",
            PageRequest {
                offset: usize::MAX,
                limit: 3,
            },
        )
        .unwrap();
    assert!(matches!(empty.items.as_slice(), []));
    assert_eq!(empty.coverage, all.coverage);
    for limit in [0, 201] {
        assert!(
            snapshot
                .search("e", PageRequest { offset: 0, limit })
                .is_err()
        );
    }
}

#[test]
fn target_tree_uses_exact_membership_and_keeps_navigation_ancestors() {
    let snapshot = model("go-flow");
    let target = snapshot
        .targets(PageRequest::default())
        .unwrap()
        .items
        .into_iter()
        .find(|row| row.name == "example.com/goflow/meter")
        .unwrap();
    let TargetRow { key, entity, .. } = target;
    let target_selection = FileSelection {
        target: Some(key),
        ..FileSelection::default()
    };
    let selected = snapshot
        .files(target_selection, PageRequest::default())
        .unwrap();
    assert_eq!(
        selected
            .items
            .iter()
            .map(|file| file.path.as_str())
            .collect::<Vec<_>>(),
        ["meter/meter.go"]
    );
    let roots = snapshot
        .children(None, target_selection, PageRequest::default())
        .unwrap();
    let [EntityRow { key: found, .. }] = roots.items.as_slice() else {
        panic!("one recorded target root");
    };
    assert_eq!(Some(found.as_str()), entity.as_deref());
    let unfiltered = snapshot
        .children(None, FileSelection::default(), PageRequest::default())
        .unwrap();
    let filtered = snapshot
        .children(
            None,
            FileSelection {
                hide_tests: true,
                ..FileSelection::default()
            },
            PageRequest::default(),
        )
        .unwrap();
    for hide_tests in [false, true] {
        let files = snapshot
            .files(
                FileSelection {
                    hide_tests,
                    ..FileSelection::default()
                },
                PageRequest::default(),
            )
            .unwrap();
        assert_eq!(
            files
                .items
                .iter()
                .any(|file| file.path == "external_test.go"),
            !hide_tests
        );
    }
    assert!(
        unfiltered
            .items
            .iter()
            .any(|item| item.name == "example.com/goflow_test")
    );
    assert!(
        filtered
            .items
            .iter()
            .all(|item| item.name != "example.com/goflow_test")
    );
    assert!(
        filtered
            .items
            .iter()
            .any(|item| item.name == "example.com/goflow/meter")
    );
    let error = snapshot
        .files(
            FileSelection {
                target: Some("nonexistent"),
                ..FileSelection::default()
            },
            PageRequest::default(),
        )
        .unwrap_err();
    assert_eq!(error, gosanja_viewer_model::QueryError::UnknownTarget);
}

#[test]
fn target_root_is_visible_only_in_its_selected_scope() {
    let mut files = fixture("go-flow");
    let mut manifest: gosanja_schema::snapshot::Manifest =
        serde_json::from_slice(files.manifest.as_deref().unwrap()).unwrap();
    let mut other = manifest.scopes[0].clone();
    other.path = "unrelated".into();
    manifest.scopes.push(other);
    files.manifest = Some(serde_json::to_vec(&manifest).unwrap());

    let snapshot = model_from_files(&files);
    let targets = snapshot.targets(PageRequest::default()).unwrap();
    let TargetRow { key, .. } = targets
        .items
        .iter()
        .find(|row| row.name == "example.com/goflow/meter")
        .unwrap();
    let page = snapshot
        .children(
            None,
            FileSelection {
                scope: Some("unrelated"),
                target: Some(key),
                hide_tests: false,
            },
            PageRequest::default(),
        )
        .unwrap();
    assert!(matches!(page.items.as_slice(), []));
}

#[test]
fn targets_gaps_and_unavailable_calls_are_queryable() {
    let snapshot = without_calls_layer("go-flow");
    let targets = snapshot.targets(PageRequest::default()).unwrap();
    let TargetRow { key, entity, .. } = targets
        .items
        .iter()
        .find(|row| row.name == "example.com/goflow")
        .unwrap();
    let page = snapshot
        .files(
            FileSelection {
                target: Some(key),
                hide_tests: true,
                ..FileSelection::default()
            },
            PageRequest::default(),
        )
        .unwrap();
    assert!(page.items.iter().any(|file| file.path == "flow.go"));
    assert!(page.items.iter().all(|file| file.test.is_none()));
    let calls = snapshot
        .relationships(
            entity.as_deref().unwrap(),
            RelationSelection {
                direction: Direction::Outgoing,
                kind: Some(Rel::Call),
                scope: None,
            },
            PageRequest::default(),
        )
        .unwrap();
    assert!(matches!(calls.items.as_slice(), []));
    assert_eq!(calls.coverage.status, CoverageStatus::Unavailable);
    assert!(
        calls
            .coverage
            .layers
            .iter()
            .any(|entry| entry.layer == Layer::Calls && entry.state == LayerState::Absent)
    );
    let gaps = snapshot
        .gaps(
            GapSelection {
                kind: Some(GapKind::OpenCall),
                file: Some("flow.go"),
                ..GapSelection::default()
            },
            PageRequest::default(),
        )
        .unwrap();
    assert!(matches!(gaps.items.as_slice(), [_, ..]));
    assert!(
        gaps.items
            .iter()
            .all(|gap| gap.gap == GapKind::OpenCall && gap.file.as_deref() == Some("flow.go"))
    );
}
