use gosanja_schema::{
    position::Range,
    snapshot::{GapKind, Rel},
};
use gosanja_viewer_model::{
    Column, CoverageStatus, Limits, SnapshotBuilder, SnapshotModel, SourceError, SourceLayer, Table,
};
use sha2::{Digest, Sha256};
use std::fmt::Write;

fn model(bytes: &[u8]) -> SnapshotModel {
    model_with_limits(bytes, Limits::default(), "present")
}

fn model_with_limits(bytes: &[u8], limits: Limits, base: &str) -> SnapshotModel {
    let manifest = serde_json::json!({
        "format":"gosanja-snapshot","schema":"0.9","tool":{"name":"fixture","version":"1"},
        "project":{"name":"coordinate fixture"},
        "scopes":[{"path":".","indexers":[],"layers":{"base":base,"syntax":"absent","calls":"absent","build":"absent"},"builds":[]}],
        "counts":{"files":1,"entities":0,"externals":0,"relations":0,"syntax":0,"gaps":0,"targets":0,"dropped_local_references":0}
    });
    let mut digest = String::new();
    for byte in Sha256::digest(bytes) {
        write!(digest, "{byte:02x}").unwrap();
    }
    let files = format!(
        "{{\"path\":\"unicode.rs\",\"bytes\":{},\"lines\":1,\"sha256\":\"{digest}\"}}\n",
        bytes.len()
    );
    let mut builder =
        SnapshotBuilder::begin(&serde_json::to_vec(&manifest).unwrap(), limits).unwrap();
    for table in Table::ALL {
        builder
            .read_table(
                table,
                if table == Table::Files {
                    files.as_bytes()
                } else {
                    &[]
                },
            )
            .unwrap();
    }
    builder.finish().unwrap()
}

#[test]
fn source_limit_and_coordinate_errors_are_exact() {
    use gosanja_viewer_model::PositionError;
    let bytes = "\nλ\r\n".as_bytes();
    let exact = model_with_limits(
        bytes,
        Limits {
            source_bytes: bytes.len(),
            ..Limits::default()
        },
        "present",
    );
    let view = exact.source("unicode.rs", bytes).unwrap();
    assert_eq!(view.text().as_bytes(), bytes);
    assert_eq!(
        view.position(0, Column::Utf8(1)),
        Err(PositionError::Column)
    );
    assert_eq!(view.position(1, Column::Utf16(1)).unwrap().offset, 3);
    assert_eq!(view.position(1, Column::Scalar(1)).unwrap().offset, 3);
    assert_eq!(
        view.position(1, Column::Utf8(1)),
        Err(PositionError::Column)
    );
    assert_eq!(view.position(3, Column::Utf8(0)), Err(PositionError::Line));
    assert_eq!(
        view.position_at_offset(bytes.len() + 1),
        Err(PositionError::Offset)
    );
    let limited = model_with_limits(
        bytes,
        Limits {
            source_bytes: bytes.len() - 1,
            ..Limits::default()
        },
        "present",
    );
    let error = limited.source("unicode.rs", bytes).unwrap_err();
    assert_eq!(error, SourceError::Limit);
    assert_eq!(error.to_string(), "source exceeds byte limit");
    assert_eq!(
        PositionError::Line.to_string(),
        "line is outside the source"
    );
}

fn source_evidence_model(bytes: &[u8]) -> SnapshotModel {
    let mut digest = String::new();
    for byte in Sha256::digest(bytes) {
        write!(digest, "{byte:02x}").unwrap();
    }
    let manifest = serde_json::json!({
        "format":"gosanja-snapshot","schema":"0.9","tool":{"name":"fixture","version":"1"},"project":{"name":"source evidence"},
        "scopes":[{"path":".","indexers":[],"layers":{"base":"present","syntax":"present","calls":"present","build":"present"},"builds":[]}],
        "counts":{"files":2,"entities":2,"externals":0,"targets":2,"relations":1,"syntax":0,"gaps":4,"dropped_local_references":0}
    });
    let mut builder =
        SnapshotBuilder::begin(&serde_json::to_vec(&manifest).unwrap(), Limits::default()).unwrap();
    for (table, rows) in [
        (
            Table::Files,
            vec![
                serde_json::json!({"path":"a.go","lines":1,"bytes":bytes.len(),"sha256":digest}),
                serde_json::json!({"path":"b.go","lines":1,"bytes":bytes.len(),"sha256":digest}),
            ],
        ),
        (
            Table::Entities,
            vec![
                serde_json::json!({"key":"from","symbol":"from","name":"from","role":"callable","def":{"file":"a.go","name":[0,0,0,1]},"src":"scip:fixture"}),
                serde_json::json!({"key":"multi","symbol":"multi","name":"multi","role":"callable","decls":[{"file":"a.go","name":[0,2,0,3]},{"file":"b.go","name":[0,5,0,6]}],"src":"scip:fixture"}),
            ],
        ),
        (Table::Externals, vec![]),
        (
            Table::Targets,
            vec![
                serde_json::json!({"key":"target","scope":".","kind":"binary","name":"target","root":{"symbol":"unresolved","anchor":{"file":"a.go","line":0,"col":7}},"src":"adapter:fixture/build"}),
                serde_json::json!({"key":"other","scope":".","kind":"binary","name":"other","src":"adapter:fixture/build"}),
            ],
        ),
        (
            Table::Relations,
            vec![
                serde_json::json!({"from":"from","to":"multi","rel":"call","mechanism":"static","resolution":"direct","sites":[["b.go",0,9,0,10]],"evidence":[{"file":"a.go","line":0},{"file":"a.go","line":0,"col":3,"end":[0,4]},{"file":"a.go","line":0,"col":4},{"file":"b.go","line":0,"col":6,"end":[0,7]}],"src":"adapter:fixture/calls"}),
            ],
        ),
        (Table::Syntax, vec![]),
        (
            Table::Gaps,
            vec![
                serde_json::json!({"gap":"unresolved-root","target":"target","layer":"build","anchor":{"file":"a.go","line":0,"col":7},"src":"adapter:fixture/build"}),
                serde_json::json!({"gap":"unresolved-root","target":"target","layer":"build","file":"a.go","anchor":{"file":"b.go","line":0,"col":8},"src":"adapter:fixture/build"}),
                serde_json::json!({"gap":"unanchored","layer":"syntax","file":"a.go","anchor":{"file":"a.go","line":0,"col":8},"src":"adapter:fixture/syntax"}),
                serde_json::json!({"gap":"open-call","file":"b.go","range":[0,7,0,8],"src":"adapter:fixture/syntax"}),
            ],
        ),
    ] {
        let mut body = String::new();
        for row in rows {
            writeln!(body, "{row}").unwrap();
        }
        builder.read_table(table, body.as_bytes()).unwrap();
    }
    builder.finish().unwrap()
}

#[test]
fn verified_spans_keep_only_local_declarations_evidence_and_normalized_gap_anchors() {
    let bytes = b"abcdefghij\n";
    let model = source_evidence_model(bytes);
    assert_eq!(
        model.source("absent.go", bytes).unwrap_err(),
        SourceError::MissingFile
    );
    let a = model.source("a.go", bytes).unwrap();
    let spans = a.spans();
    let decls: Vec<_> = spans
        .iter()
        .filter(|span| matches!(span.layer, SourceLayer::Declaration { .. }))
        .map(|span| span.recorded)
        .collect();
    assert_eq!(decls, [Range::new(0, 2, 0, 3)]);
    assert_eq!(
        a.entity_at(0, Column::Utf8(2)).unwrap()[0].entity.name,
        "multi"
    );
    assert_eq!(a.entity_at(0, Column::Utf8(5)).unwrap().len(), 0);
    let call_sites: Vec<_> = spans
        .iter()
        .filter(|span| {
            matches!(
                span.layer,
                SourceLayer::Relation {
                    kind: Rel::Call,
                    target: "multi",
                    ..
                }
            )
        })
        .map(|span| span.recorded)
        .collect();
    assert_eq!(call_sites, [Range::new(0, 3, 0, 4)]);
    let gap_spans: Vec<_> = spans
        .iter()
        .filter(|span| matches!(span.layer, SourceLayer::Gap(_)))
        .map(|span| span.recorded)
        .collect();
    assert_eq!(gap_spans, [Range::new(0, 7, 0, 7)]);
    let a_coverage = a.coverage();
    assert_eq!(a_coverage.status, CoverageStatus::Partial);
    assert!(a_coverage.issues.iter().all(|issue| !matches!(issue, gosanja_viewer_model::CoverageIssue::Gap { row, .. } if row.gap == GapKind::OpenCall)));
    let b = model.source("b.go", bytes).unwrap();
    assert!(b.coverage().issues.iter().any(|issue| matches!(issue, gosanja_viewer_model::CoverageIssue::Gap { row, .. } if row.gap == GapKind::OpenCall)));
}

#[test]
fn recorded_source_and_sites_keep_their_own_evidence() {
    use gosanja_viewer_model::{
        Direction, GapSelection, PageRequest, RelationSelection, RelationSite,
    };
    let bytes = b"abcdefghij\n";
    let model = source_evidence_model(bytes);
    let result = model
        .relationships(
            "from",
            RelationSelection {
                direction: Direction::Outgoing,
                kind: Some(Rel::Call),
                scope: None,
            },
            PageRequest::default(),
        )
        .unwrap();
    let id = result.items[0].id;
    let matched = model
        .gaps(
            GapSelection {
                entity: Some("multi"),
                ..GapSelection::default()
            },
            PageRequest::default(),
        )
        .unwrap();
    assert!(matches!(matched.items.as_slice(), []));
    let top = model
        .children(
            None,
            gosanja_viewer_model::FileSelection::default(),
            PageRequest::default(),
        )
        .unwrap();
    assert!(top.items.iter().any(|entity| entity.name == "multi"));
    let mut observations = Vec::new();
    for offset in 0..5 {
        let page = model
            .relationship_sites(id, PageRequest { offset, limit: 1 })
            .unwrap();
        assert_eq!(page.next_offset, (offset < 4).then_some(offset + 1));
        let [site] = page.items.as_slice() else {
            panic!("one observation per page");
        };
        observations.push(match site {
            RelationSite::Evidence(evidence) => (evidence.file.as_deref(), evidence.col),
            RelationSite::Site { site, .. } => (Some(site.file()), Some(site.range().start().1)),
        });
    }
    assert_eq!(
        observations,
        [
            (Some("a.go"), None),
            (Some("a.go"), Some(3)),
            (Some("a.go"), Some(4)),
            (Some("b.go"), Some(6)),
            (Some("b.go"), Some(9))
        ]
    );

    let only_file = model_with_limits(bytes, Limits::default(), "absent");
    assert_eq!(
        only_file
            .source("unicode.rs", bytes)
            .unwrap()
            .coverage()
            .status,
        CoverageStatus::Partial
    );
}

#[test]
fn target_views_do_not_attribute_another_targets_root_gap() {
    use gosanja_viewer_model::{FileSelection, PageRequest};
    let model = source_evidence_model(b"abcdefghij\n");
    for target in ["target", "other"] {
        let selection = FileSelection {
            target: Some(target),
            ..FileSelection::default()
        };
        let files = model.files(selection, PageRequest::default()).unwrap();
        let children = model
            .children(None, selection, PageRequest::default())
            .unwrap();
        for coverage in [files.coverage, children.coverage] {
            assert_eq!(coverage.issues.iter().any(|issue| matches!(issue,
                gosanja_viewer_model::CoverageIssue::Gap { row, .. } if row.gap == GapKind::UnresolvedRoot
            )), target == "target");
        }
    }
}

#[test]
fn verified_source_keeps_line_and_column_only_calls_without_ranges() {
    use gosanja_viewer_model::CallAnchor;
    let bytes = b"abcdefghij\n";
    let model = source_evidence_model(bytes);
    let source = model.source("a.go", bytes).unwrap();
    let observations = source.call_observations();
    let [line, point] = observations.as_slice() else {
        panic!("one line and one point observation");
    };
    assert_eq!(line.anchor, Ok(CallAnchor::Line(0)));
    assert_eq!(
        point.anchor,
        source.position(0, Column::Utf8(4)).map(CallAnchor::Point)
    );
    assert_eq!(line.evidence.col, None);
    assert_eq!(point.evidence.col, Some(4));
    assert_eq!((line.target, point.target), ("multi", "multi"));
    assert_eq!(line.provenance, "adapter:fixture/calls");
    assert_eq!(model.source("b.go", bytes).unwrap().call_observations(), []);
}

#[test]
fn verified_golden_source_exposes_exact_spans_and_innermost_entity() {
    use gosanja_schema::{position::Range, snapshot::Rel};
    use gosanja_viewer_model::SourceLayer;

    let mut builder = SnapshotBuilder::begin(
        include_bytes!("../../../fixtures/go-flow/expected/manifest.json"),
        Limits::default(),
    )
    .unwrap();
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/go-flow");
    for table in Table::ALL {
        builder
            .read_table(
                table,
                &std::fs::read(fixture.join("expected").join(table.file_name())).unwrap(),
            )
            .unwrap();
    }
    let snapshot = builder.finish().unwrap();
    let source = snapshot
        .source(
            "meter/meter.go",
            include_bytes!("../../../fixtures/go-flow/meter/meter.go"),
        )
        .unwrap();
    let spans = source.spans();
    assert!(spans.iter().any(|span| matches!(span.layer,
        SourceLayer::Relation { kind: Rel::Ref, target, .. } if target.ends_with("Box#item.")
    ) && span.recorded == Range::new(20, 35, 20, 39)
        && span.anchor.is_ok()));
    assert!(
        spans
            .iter()
            .any(|span| matches!(span.layer, SourceLayer::Outline { .. }) && span.anchor.is_ok())
    );

    let [exact] = source
        .entity_at(20, Column::Utf8(16))
        .unwrap()
        .try_into()
        .unwrap();
    assert_eq!(exact.entity.name, "Get");
    let [inside] = source
        .entity_at(20, Column::Utf8(36))
        .unwrap()
        .try_into()
        .unwrap();
    assert_eq!(inside.entity.name, "Get");
    assert_eq!(
        inside
            .breadcrumb
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        ["example.com/goflow/meter", "Box", "Get"]
    );
    let gosanja_schema::snapshot::EntityRow { key, .. } = inside.entity;
    let candidate = snapshot.source_candidates(key).unwrap()[0];
    assert_eq!(candidate.name, Range::new(20, 16, 20, 19));
    assert_eq!(candidate.body, Some(Range::new(20, 0, 20, 41)));

    // A package declared in several files covers each of them outside its definitions.
    let source = snapshot
        .source(
            "flow.go",
            include_bytes!("../../../fixtures/go-flow/flow.go"),
        )
        .unwrap();
    let [import] = source
        .entity_at(3, Column::Utf8(5))
        .unwrap()
        .try_into()
        .unwrap();
    assert_eq!(import.entity.name, "example.com/goflow");
    assert!(import.entity.decls.is_some());
    assert!(source.spans().iter().any(|span| {
        matches!(span.layer, SourceLayer::DefinitionBody { entity } if entity.decls.is_some())
            && span.recorded == Range::new(0, 0, 126, 15)
            && span.anchor.is_ok()
    }));
}

#[test]
fn a_wide_definition_name_cannot_mask_a_stricter_body() {
    use gosanja_schema::position::Range;
    let bytes = b"mod { f(){x;} g(){y;} }\n";
    let mut digest = String::new();
    for byte in Sha256::digest(bytes) {
        write!(digest, "{byte:02x}").unwrap();
    }
    let manifest = br#"{"format":"gosanja-snapshot","schema":"0.9","tool":{"name":"fixture","version":"1"},"project":{"name":"wide definition"},"scopes":[{"path":".","indexers":[],"layers":{"base":"present","syntax":"absent","calls":"absent","build":"absent"},"builds":[]}],"counts":{"files":1,"entities":4,"externals":0,"relations":0,"syntax":0,"gaps":0,"targets":0,"dropped_local_references":0}}"#;
    let files = format!(
        "{{\"path\":\"wide.rs\",\"bytes\":{},\"lines\":1,\"sha256\":\"{digest}\"}}\n",
        bytes.len()
    );
    let entities = concat!(
        r#"{"key":"m","symbol":"m","name":"m","role":"container","def":{"file":"wide.rs","name":[0,0,0,22]},"src":"scip:fixture"}"#,
        "\n",
        r#"{"key":"f","symbol":"f","name":"f","parent":"m","role":"callable","def":{"file":"wide.rs","name":[0,6,0,7],"body":[0,6,0,14]},"src":"scip:fixture"}"#,
        "\n",
        r#"{"key":"g","symbol":"g","name":"g","parent":"m","role":"callable","def":{"file":"wide.rs","name":[0,14,0,15],"body":[0,9,0,21]},"src":"scip:fixture"}"#,
        "\n",
        r#"{"key":"h","symbol":"h","name":"h","parent":"m","role":"callable","def":{"file":"wide.rs","name":[0,11,0,12],"body":[0,11,0,14]},"src":"scip:fixture"}"#,
        "\n",
    );
    let mut builder = SnapshotBuilder::begin(manifest, Limits::default()).unwrap();
    for table in Table::ALL {
        let content = match table {
            Table::Files => files.as_bytes(),
            Table::Entities => entities.as_bytes(),
            _ => &[],
        };
        builder.read_table(table, content).unwrap();
    }
    let model = builder.finish().unwrap();
    let source = model.source("wide.rs", bytes).unwrap();
    let [inside] = source
        .entity_at(0, Column::Utf8(8))
        .unwrap()
        .try_into()
        .unwrap();
    assert_eq!(inside.entity.name, "f");
    assert_eq!(inside.range, source.range(Range::new(0, 6, 0, 14)).unwrap());
    let matches = source.entity_at(0, Column::Utf8(10)).unwrap();
    assert_eq!(
        matches
            .iter()
            .map(|item| item.entity.name.as_str())
            .collect::<Vec<_>>(),
        ["f", "g"]
    );
    let [narrow] = source
        .entity_at(0, Column::Utf8(12))
        .unwrap()
        .try_into()
        .unwrap();
    assert_eq!(
        narrow.entity.name, "h",
        "the body with the later start wins even when the ends match"
    );
    let [at_end] = source
        .entity_at(0, Column::Utf8(14))
        .unwrap()
        .try_into()
        .unwrap();
    assert_eq!(at_end.entity.name, "g");
}

#[test]
fn round_trips_coordinates_for_crlf_and_unicode() {
    let bytes = "aé🎈e\u{301}\r\n".as_bytes();
    let snapshot = model(bytes);
    let source = snapshot.source("unicode.rs", bytes).unwrap();
    for (byte, utf16, scalar) in [
        (0, 0, 0),
        (1, 1, 1),
        (3, 2, 2),
        (7, 4, 3),
        (8, 5, 4),
        (10, 6, 5),
        (11, 7, 6),
    ] {
        let point = source.position(0, Column::Utf8(byte)).unwrap();
        assert_eq!(
            (point.utf8, point.utf16, point.scalar, point.offset),
            (byte, utf16, scalar, byte as usize)
        );
        assert_eq!(source.position(0, Column::Utf16(utf16)), Ok(point));
        assert_eq!(source.position(0, Column::Scalar(scalar)), Ok(point));
        assert_eq!(source.position_at_offset(byte as usize), Ok(point));
    }
    assert_eq!(
        source.position_at_offset(bytes.len()).unwrap(),
        source.position(1, Column::Utf8(0)).unwrap()
    );
    assert!(source.position(0, Column::Utf8(2)).is_err());
    assert!(source.position(0, Column::Utf16(3)).is_err());
    assert!(source.position(0, Column::Scalar(8)).is_err());
}

#[test]
fn trust_failures_do_not_offer_a_source_view() {
    let snapshot = model(b"a\r\n");
    assert_eq!(
        snapshot.source("missing", b"a\r\n").unwrap_err(),
        SourceError::MissingFile
    );
    assert_eq!(
        snapshot.source("unicode.rs", b"a\n").unwrap_err(),
        SourceError::SizeMismatch
    );
    assert_eq!(
        snapshot.source("unicode.rs", b"b\r\n").unwrap_err(),
        SourceError::DigestMismatch
    );
    let invalid = model(b"\xff\n");
    assert_eq!(
        invalid.source("unicode.rs", b"\xff\n").unwrap_err(),
        SourceError::InvalidUtf8
    );
}

#[test]
fn owned_verified_source_preserves_coordinates_and_checks_the_next_model() {
    let bytes = "alpha🦀x\r\nz\n".as_bytes();
    let snapshot = model(bytes);
    let saved = snapshot
        .verify_source("unicode.rs".into(), bytes.to_vec())
        .unwrap();
    let borrowed = snapshot.source("unicode.rs", bytes).unwrap();
    for model in [&snapshot, &model(bytes)] {
        let reusable = model.verified_source(&saved).unwrap();
        assert_eq!(reusable.text().as_bytes(), bytes);
        assert_eq!(
            reusable.position(0, Column::Utf8(9)),
            borrowed.position(0, Column::Utf8(9))
        );
        assert_eq!(
            reusable.position(2, Column::Utf8(0)),
            borrowed.position(2, Column::Utf8(0))
        );
    }
    let different = model("alpha🦀y\r\nz\n".as_bytes());
    assert_eq!(
        different.verified_source(&saved).unwrap_err(),
        SourceError::DigestMismatch
    );
}
