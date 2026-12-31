use std::path::Path;

use gosanja_core::validate::validate;
use gosanja_core::write::SnapshotFiles;
use gosanja_viewer_model::{
    Limits, LoadError, LoadErrorKind, SnapshotBuilder, SnapshotModel, Table,
};

#[test]
fn manifest_schema_and_exact_limits() {
    let files = fixture("rust-basic");
    let manifest = files.manifest.as_deref().unwrap();
    for exact in [
        Limits {
            snapshot_bytes: manifest.len(),
            ..Limits::default()
        },
        Limits {
            table_bytes: manifest.len(),
            ..Limits::default()
        },
        Limits {
            records: 54,
            ..Limits::default()
        },
    ] {
        SnapshotBuilder::begin(manifest, exact).unwrap();
    }
    for (path, value) in [
        ("/format", "wrong".into()),
        ("/scopes", serde_json::json!([])),
        ("/scopes/0/path", "../outside".into()),
        ("/scopes/0/layers/calls", "undefined".into()),
        ("/scopes/0/layers/base", "not-requested".into()),
    ] {
        let mut row: serde_json::Value = serde_json::from_slice(manifest).unwrap();
        *row.pointer_mut(path).unwrap() = value;
        let err = SnapshotBuilder::begin(&serde_json::to_vec(&row).unwrap(), Limits::default())
            .unwrap_err();
        assert_eq!(err.kind, LoadErrorKind::Malformed, "{path}");
        assert_eq!(err.file, "manifest.json");
    }
}

#[test]
fn a_build_context_holds_names_the_options_can_give() {
    let files = fixture("rust-basic");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(files.manifest.as_deref().unwrap()).unwrap();
    let mut begin = |target: &str, features: &[&str]| {
        manifest["scopes"][0]["context"] =
            serde_json::json!({"target": target, "features": features});
        SnapshotBuilder::begin(&serde_json::to_vec(&manifest).unwrap(), Limits::default())
            .map(drop)
            .map_err(|error| error.kind)
    };
    for features in [&[] as &[&str], &["_race", "debug", "x/y"]] {
        assert_eq!(begin("linux-amd64", features), Ok(()));
    }
    for (target, features) in [
        ("", &[] as &[&str]),
        ("linux amd64/", &[]),
        ("linux-amd64", &["a", "a"]),
        ("linux-amd64", &["b", "a"]),
        ("linux-amd64", &["a,b"]),
    ] {
        assert_eq!(
            begin(target, features),
            Err(LoadErrorKind::Malformed),
            "{target:?} {features:?}"
        );
    }
}

#[test]
fn exact_manifest_budget_is_consumed_by_the_first_table() {
    let files = fixture("rust-basic");
    let manifest = files.manifest.as_deref().unwrap();
    let limits = Limits {
        snapshot_bytes: manifest.len(),
        ..Limits::default()
    };
    let mut builder = SnapshotBuilder::begin(manifest, limits).unwrap();
    let error = builder
        .read_table(Table::Files, files.files.as_deref().unwrap())
        .unwrap_err();
    assert_eq!(
        (error.kind, error.file),
        (LoadErrorKind::Limit, "files.jsonl")
    );
}

#[test]
fn overreported_table_cannot_spend_the_next_tables_record_budget() {
    let mut files = fixture("rust-basic");
    let manifest = serde_json::json!({
        "format": "gosanja-snapshot", "schema": "0.9", "tool": {"name":"test", "version":"1"},
        "project":{"name":"budget"}, "scopes":[{"path":".","indexers":[],
            "layers":{"base":"present","syntax":"absent","calls":"absent","build":"absent"},"builds":[]}],
        "counts":{"files":2,"entities":1,"externals":0,"targets":0,"relations":0,"syntax":0,"gaps":0,
            "dropped_local_references":0}
    });
    files.manifest = Some(serde_json::to_vec(&manifest).unwrap());
    let error = load(
        &files,
        Limits {
            records: 3,
            ..Limits::default()
        },
    )
    .unwrap_err();
    assert_eq!(
        (error.kind, error.file, error.line),
        (LoadErrorKind::Limit, "entities.jsonl", Some(2))
    );
    assert_eq!(error.to_string(), "entities.jsonl:2: record exceeds limit");
}

#[test]
fn canonical_paths_refuse_resolution_and_platform_aliases() {
    for invalid in [
        "/absolute.rs",
        "a/../b.rs",
        "a/./b.rs",
        "a//b.rs",
        "Q:/absolute.rs",
        "path\\file.rs",
        "path\0file.rs",
    ] {
        let mut files = fixture("rust-basic");
        mutate_first(files.files.as_mut().unwrap(), |row| {
            row["path"] = invalid.into();
        });
        let error = load(&files, Limits::default()).unwrap_err();
        assert_eq!(
            (error.kind, error.file, error.line),
            (LoadErrorKind::Malformed, "files.jsonl", Some(1)),
            "{invalid:?}"
        );
    }
}

fn malformed_row(
    fixture_name: &str,
    table: Table,
    patch: impl FnOnce(&mut serde_json::Value),
) -> LoadError {
    let mut files = fixture(fixture_name);
    let rows = match table {
        Table::Files => &mut files.files,
        Table::Entities => &mut files.entities,
        Table::Targets => &mut files.targets,
        Table::Relations => &mut files.relations,
        Table::Syntax => &mut files.syntax,
        Table::Gaps => &mut files.gaps,
        Table::Externals => &mut files.externals,
    };
    mutate_first(rows.as_mut().unwrap(), patch);
    load(&files, Limits::default()).unwrap_err()
}

#[test]
fn file_and_target_rows_reject_corrupt_membership() {
    for (field, value) in [
        ("test", "file".into()),
        ("constraint", "test".into()),
        ("targets", serde_json::json!(["target"])),
    ] {
        let error = malformed_row("rust-basic", Table::Files, |row| row[field] = value);
        assert_eq!(error.detail, "file build facts lack a present build layer");
    }
    for (table, field, value, kind) in [
        (
            Table::Targets,
            "scope",
            "elsewhere".into(),
            LoadErrorKind::Dangling,
        ),
        (Table::Targets, "key", "".into(), LoadErrorKind::Malformed),
        (
            Table::Targets,
            "entity",
            "absent".into(),
            LoadErrorKind::Dangling,
        ),
        (
            Table::Targets,
            "root",
            serde_json::json!({"symbol":"incorrect"}),
            LoadErrorKind::Malformed,
        ),
        (
            Table::Files,
            "sha256",
            "short".into(),
            LoadErrorKind::Malformed,
        ),
        (
            Table::Files,
            "sha256",
            "z".repeat(64).into(),
            LoadErrorKind::Malformed,
        ),
        (
            Table::Files,
            "test",
            "new-class".into(),
            LoadErrorKind::Malformed,
        ),
        (
            Table::Files,
            "targets",
            serde_json::json!([]),
            LoadErrorKind::Malformed,
        ),
        (
            Table::Files,
            "targets",
            serde_json::json!(["z", "a"]),
            LoadErrorKind::Malformed,
        ),
        (
            Table::Files,
            "targets",
            serde_json::json!(["unknown"]),
            LoadErrorKind::Dangling,
        ),
    ] {
        let error = malformed_row("go-flow", table, |row| row[field] = value);
        assert_eq!(
            (error.kind, error.file),
            (kind, table.file_name()),
            "{field}"
        );
    }

    let mut files = fixture("go-flow");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(files.manifest.as_deref().unwrap()).unwrap();
    let mut nested = manifest["scopes"][0].clone();
    nested["path"] = "meter".into();
    manifest["scopes"].as_array_mut().unwrap().push(nested);
    files.manifest = Some(serde_json::to_vec(&manifest).unwrap());
    let error = load(&files, Limits::default()).unwrap_err();
    assert_eq!(error.kind, LoadErrorKind::Malformed);
    assert_eq!(error.detail, "file target belongs to a different scope");
}

#[test]
fn entity_rows_enforce_joins_and_disjoint_shapes() {
    let error = malformed_row("go-flow", Table::Entities, |row| row["key"] = "".into());
    assert_eq!(
        (error.kind, error.file),
        (LoadErrorKind::Malformed, "entities.jsonl")
    );
    for (field, value, expected) in [
        ("role", "new-role".into(), LoadErrorKind::Malformed),
        (
            "key_stability",
            "new-stability".into(),
            LoadErrorKind::Malformed,
        ),
        ("test", "new-test".into(), LoadErrorKind::Malformed),
        ("group", true.into(), LoadErrorKind::Malformed),
        ("virtual", true.into(), LoadErrorKind::Malformed),
        ("member_of", "absent".into(), LoadErrorKind::Dangling),
        ("def", serde_json::Value::Null, LoadErrorKind::Malformed),
        (
            "def",
            serde_json::json!({"file":"src/lib.rs","name":[1,1,1,0]}),
            LoadErrorKind::Malformed,
        ),
        (
            "def",
            serde_json::json!({"file":"absent.rs","name":[1,0,1,1]}),
            LoadErrorKind::Dangling,
        ),
        (
            "decls",
            serde_json::json!([{"file":"src/lib.rs","name":[0,0,0,1]}]),
            LoadErrorKind::Malformed,
        ),
    ] {
        let error = malformed_row("go-flow", Table::Entities, |row| row[field] = value);
        // Check range order before resolving the file.
        assert_eq!(
            (error.kind, error.file),
            (expected, "entities.jsonl"),
            "{field}"
        );
    }
    for (edits, detail) in [
        (
            serde_json::json!({"group":true,"def":null,"decls":[{"file":"meter/meter.go","name":[0,8,0,13]},{"file":"meter/meter.go","name":[1,0,1,1]}]}),
            "invalid entity variant or enum",
        ),
        (
            serde_json::json!({"decls":[{"file":"meter/meter.go","name":[0,8,0,13]},{"file":"meter/meter.go","name":[1,0,1,1]}]}),
            "invalid entity variant or enum",
        ),
        (
            serde_json::json!({"group":true,"virtual":true,"def":null}),
            "invalid entity variant or enum",
        ),
        (
            serde_json::json!({"decls":[{"file":"meter/meter.go","name":[0,8,0,13]}],"def":null}),
            "declarations must be distinct and ordered",
        ),
        (
            serde_json::json!({"decls":[{"file":"meter/meter.go","name":[0,8,0,13]},{"file":"meter/meter.go","name":[0,8,0,13]}],"def":null}),
            "declarations must be distinct and ordered",
        ),
        (
            serde_json::json!({"decls":[{"file":"flow.go","name":[0,8,0,12]},{"file":"meter/meter.go","name":[0,8,0,13],"body":[29,1,0,0],"body_src":"scip:t"}],"def":null}),
            "reversed definition body",
        ),
    ] {
        let error = malformed_row("go-flow", Table::Entities, |row| {
            row.as_object_mut()
                .unwrap()
                .extend(edits.as_object().unwrap().clone());
        });
        assert_eq!(error.detail, detail);
    }
}

#[test]
fn call_evidence_rejects_incomplete_or_reversed_locations() {
    let go = serde_json::json!({"file":"calls-app/src/bin/extra.rs","line":1,"col":4,"end":[1,3]});
    for evidence in [
        go,
        serde_json::json!({"file":"calls-app/src/bin/extra.rs"}),
        serde_json::json!({"file":"calls-app/src/bin/extra.rs","line":1,"end":[1,1]}),
        serde_json::json!({"line":1}),
        serde_json::json!({"col":1}),
        serde_json::json!({"end":[1,1]}),
    ] {
        let error = malformed_row("rust-calls", Table::Relations, |row| {
            row["evidence"] = serde_json::json!([evidence]);
        });
        assert_eq!(
            (error.kind, error.file, error.line),
            (LoadErrorKind::Malformed, "relations.jsonl", Some(1))
        );
    }
    for (field, value) in [
        ("roles", serde_json::json!(["read"])),
        (
            "syntax_import_sites",
            serde_json::json!([["calls-app/src/bin/extra.rs", 1, 1, 1, 2]]),
        ),
        ("mechanism", serde_json::Value::Null),
        ("resolution", serde_json::Value::Null),
        ("evidence", serde_json::Value::Null),
        ("mechanism", "future-mechanism".into()),
        ("resolution", "future-resolution".into()),
    ] {
        let error = malformed_row("rust-calls", Table::Relations, |row| row[field] = value);
        assert_eq!(
            (error.kind, error.file, error.line),
            (LoadErrorKind::Malformed, "relations.jsonl", Some(1)),
            "{field}"
        );
    }

    let mut fixture = fixture("rust-calls");
    mutate_first(fixture.relations.as_mut().unwrap(), |row| {
        let start = &row["evidence"][0];
        row["evidence"][0]["end"] = serde_json::json!([start["line"], start["col"]]);
    });
    assert_eq!(
        load(&fixture, Limits::default())
            .unwrap()
            .manifest()
            .counts
            .relations,
        serde_json::from_slice::<gosanja_schema::snapshot::Manifest>(
            fixture.manifest.as_deref().unwrap()
        )
        .unwrap()
        .counts
        .relations
    );
}

#[test]
fn syntax_rejects_unknown_node_kinds_and_reversed_extents() {
    for (field, value) in [
        ("k", "future-node".into()),
        ("range", serde_json::json!([1, 2, 1, 1])),
        ("callee", serde_json::json!([1, 2, 1, 1])),
    ] {
        let error = malformed_row("go-flow", Table::Syntax, |row| {
            row["outline"] = serde_json::json!([{"k":"call","range":[0,0,0,1]}]);
            row["outline"][0][field] = value;
        });
        assert_eq!(
            (error.kind, error.file),
            (LoadErrorKind::Malformed, "syntax.jsonl"),
            "{field}"
        );
    }
}

#[test]
fn relation_and_gap_joins_reject_damaged_evidence() {
    let span = serde_json::json!([["flow.go", 2, 0, 2, 1]]);
    for (field, value, expected) in [
        (
            "roles",
            serde_json::json!(["future-role"]),
            LoadErrorKind::Malformed,
        ),
        ("from", "absent".into(), LoadErrorKind::Dangling),
        (
            "sites",
            serde_json::json!([["absent.go", 1, 0, 1, 1]]),
            LoadErrorKind::Dangling,
        ),
        ("sites", serde_json::Value::Null, LoadErrorKind::Malformed),
        ("mechanism", "future".into(), LoadErrorKind::Malformed),
        ("mechanism", "static".into(), LoadErrorKind::Malformed),
        ("resolution", "future".into(), LoadErrorKind::Malformed),
        ("resolution", "declared".into(), LoadErrorKind::Malformed),
        ("evidence", serde_json::json!([]), LoadErrorKind::Malformed),
    ] {
        let error = malformed_row("go-flow", Table::Relations, |row| row[field] = value);
        assert_eq!(
            (error.kind, error.file),
            (expected, "relations.jsonl"),
            "{field}"
        );
    }
    for (field, value, expected) in [
        ("gap", "new-gap".into(), LoadErrorKind::Malformed),
        ("layer", "new-layer".into(), LoadErrorKind::Malformed),
        ("file", "../outside".into(), LoadErrorKind::Malformed),
        (
            "anchor",
            serde_json::json!({"file":"../outside","line":0}),
            LoadErrorKind::Malformed,
        ),
        ("detail", "unknown-detail".into(), LoadErrorKind::Malformed),
        ("scope", "absent".into(), LoadErrorKind::Dangling),
        ("target", "absent".into(), LoadErrorKind::Dangling),
        (
            "keys",
            serde_json::json!(["absent"]),
            LoadErrorKind::Dangling,
        ),
        (
            "range",
            span[0].as_array().unwrap()[1..].into(),
            LoadErrorKind::Dangling,
        ),
    ] {
        let error = malformed_row("go-flow", Table::Gaps, |row| row[field] = value);
        assert_eq!(
            (error.kind, error.file),
            (expected, "gaps.jsonl"),
            "{field}"
        );
    }
}

fn fixture(name: &str) -> SnapshotFiles {
    SnapshotFiles::read(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(name)
            .join("expected"),
    )
}

#[test]
fn byte_limits_allow_exact_boundaries_and_reject_one_byte_less() {
    let files = fixture("rust-basic");
    let chunks: Vec<_> = files
        .named()
        .into_iter()
        .map(|(_, bytes)| bytes.unwrap())
        .collect();
    let snapshot_bytes = chunks.iter().map(|bytes| bytes.len()).sum::<usize>();
    let table_bytes = chunks.iter().map(|bytes| bytes.len()).max().unwrap();
    let record_bytes = chunks[1..]
        .iter()
        .flat_map(|bytes| bytes.split(|byte| *byte == b'\n'))
        .map(<[u8]>::len)
        .max()
        .unwrap();
    let exact = Limits {
        snapshot_bytes,
        table_bytes,
        record_bytes,
        ..Limits::default()
    };
    assert_eq!(load(&files, exact).unwrap().manifest().counts.relations, 27);
    for limits in [
        Limits {
            snapshot_bytes: snapshot_bytes - 1,
            ..exact
        },
        Limits {
            table_bytes: table_bytes - 1,
            ..exact
        },
        Limits {
            record_bytes: record_bytes - 1,
            ..exact
        },
    ] {
        let err = load(&files, limits).unwrap_err();
        assert_eq!(err.kind, LoadErrorKind::Limit);
    }
    let manifest = chunks[0];
    for limits in [
        Limits {
            snapshot_bytes: manifest.len() - 1,
            ..exact
        },
        Limits {
            table_bytes: manifest.len() - 1,
            ..exact
        },
    ] {
        assert_eq!(
            SnapshotBuilder::begin(manifest, limits).unwrap_err().kind,
            LoadErrorKind::Limit
        );
    }
}

fn load(files: &SnapshotFiles, limits: Limits) -> Result<SnapshotModel, LoadError> {
    let mut builder = SnapshotBuilder::begin(files.manifest.as_deref().unwrap(), limits)?;
    for table in Table::ALL {
        if let Some((_, Some(bytes))) = files
            .named()
            .into_iter()
            .find(|(name, _)| *name == table.file_name())
        {
            builder.read_table(table, bytes)?;
        }
    }
    builder.finish()
}

#[test]
fn all_snapshot_tables_are_loaded() {
    for (name, expected) in [
        ("rust-basic", (2, 13, 27, 0)),
        ("go-flow", (6, 44, 115, 3)),
        ("ts-flow", (11, 84, 151, 2)),
    ] {
        let model = load(&fixture(name), Limits::default()).unwrap();
        let counts = &model.manifest().counts;
        assert_eq!(
            (
                counts.files,
                counts.entities,
                counts.relations,
                counts.targets
            ),
            expected
        );
    }
    load(&fixture("rust-calls"), Limits::default()).unwrap();
    load(&fixture("rust-targets"), Limits::default()).unwrap();
}

#[test]
fn rejects_unsupported_versions_before_any_table() {
    let files = fixture("rust-basic");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(files.manifest.as_deref().unwrap()).unwrap();
    manifest["schema"] = "0.8".into();
    let error = SnapshotBuilder::begin(&serde_json::to_vec(&manifest).unwrap(), Limits::default())
        .unwrap_err();
    assert_eq!(error.kind, LoadErrorKind::Version);
}

#[test]
fn a_missing_or_repeated_table_is_an_error_even_when_empty() {
    let mut files = fixture("rust-basic");
    files.gaps = None;
    let error = load(&files, Limits::default()).unwrap_err();
    assert_eq!(
        (error.kind, error.file),
        (LoadErrorKind::MissingTable, "gaps.jsonl")
    );
    let mut builder =
        SnapshotBuilder::begin(files.manifest.as_deref().unwrap(), Limits::default()).unwrap();
    let file_bytes = files.files.as_deref().unwrap();
    builder.read_table(Table::Files, file_bytes).unwrap();
    assert_eq!(
        builder
            .read_table(Table::Files, file_bytes)
            .unwrap_err()
            .kind,
        LoadErrorKind::TableOrder
    );
    assert!(builder.finish().is_err());
}

fn mutate_first(bytes: &mut Vec<u8>, change: impl FnOnce(&mut serde_json::Value)) {
    let newline = bytes.iter().position(|b| *b == b'\n').unwrap();
    let mut row: serde_json::Value = serde_json::from_slice(&bytes[..newline]).unwrap();
    change(&mut row);
    drop(bytes.splice(..newline, serde_json::to_vec(&row).unwrap()));
}

#[test]
fn matches_the_core_on_bad_shapes_and_dangling_endpoints() {
    for (table, field, value, expected) in [
        (Table::Entities, "name", 42.into(), LoadErrorKind::Malformed),
        (
            Table::Relations,
            "to",
            "missing".into(),
            LoadErrorKind::Dangling,
        ),
        (
            Table::Relations,
            "rel",
            "future".into(),
            LoadErrorKind::Malformed,
        ),
        (
            Table::Entities,
            "parent",
            "missing".into(),
            LoadErrorKind::Dangling,
        ),
    ] {
        let mut files = fixture("rust-basic");
        let data = match table {
            Table::Entities => files.entities.as_mut().unwrap(),
            Table::Relations => files.relations.as_mut().unwrap(),
            _ => unreachable!(),
        };
        mutate_first(data, |row| row[field] = value);
        let error = load(&files, Limits::default()).unwrap_err();
        assert_eq!(error.kind, expected);
        assert_eq!(error.file, table.file_name());
        assert_eq!(error.line, Some(1));
        assert!(
            validate(&files, None)
                .unwrap()
                .iter()
                .any(|diagnostic| diagnostic.file == table.file_name())
        );
    }
}

#[test]
fn rejects_record_limit_before_collecting_rows() {
    let limits = Limits {
        records: 3,
        ..Limits::default()
    };
    assert_eq!(
        load(&fixture("rust-basic"), limits).unwrap_err().kind,
        LoadErrorKind::Limit
    );
}

#[test]
fn rejects_parent_cycle_and_invalid_framing() {
    let mut files = fixture("rust-basic");
    mutate_first(files.entities.as_mut().unwrap(), |row| {
        row["parent"] = row["key"].clone();
    });
    assert_eq!(
        load(&files, Limits::default()).unwrap_err().kind,
        LoadErrorKind::Cycle
    );

    let mut files = fixture("rust-basic");
    files.files.as_mut().unwrap().pop();
    assert_eq!(
        load(&files, Limits::default()).unwrap_err().kind,
        LoadErrorKind::Malformed
    );
}

#[test]
fn checks_manifest_counts_against_actual_rows() {
    let mut files = fixture("rust-basic");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(files.manifest.as_deref().unwrap()).unwrap();
    manifest["counts"]["targets"] = 1.into();
    files.manifest = Some(serde_json::to_vec(&manifest).unwrap());
    let error = load(&files, Limits::default()).unwrap_err();
    assert_eq!(
        (error.kind, error.file),
        (LoadErrorKind::Count, "targets.jsonl")
    );
}
