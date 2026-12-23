use super::*;

// The adapter's own extent check, through the engine.

/// The fixture with `app/src/probe.rs` holding `source`, its index extended by a document for
/// it, indexed through the engine; returns the snapshot directory.
fn probe(source: &str, occurrences: Vec<Occurrence>) -> (Case, PathBuf) {
    probes(vec![("app/src/probe.rs", source.to_owned(), occurrences)])
}

/// The fixture with more source files, each with a document of its own in the index.
fn probes(files: Vec<(&str, String, Vec<Occurrence>)>) -> (Case, PathBuf) {
    let (case, root) = rust_flow();
    let mut index = Index::parse_from_bytes(&fs::read(root.join("index.scip")).expect("an index"))
        .expect("SCIP");
    for (path, source, occurrences) in files {
        fs::write(root.join(path), source).expect("write");
        index.documents.push(Document {
            relative_path: path.into(),
            language: "rust".into(),
            position_encoding: PositionEncoding::UTF8CodeUnitOffsetFromLineStart.into(),
            occurrences,
            ..Default::default()
        });
    }
    fs::write(
        root.join("index.scip"),
        index.write_to_bytes().expect("encodable"),
    )
    .expect("write");
    let before = listing(&root);
    let out = case.temp.path().join("snapshot");
    ok(&index_run(&case, &root, &out));
    assert_eq!(listing(&root), before);
    (case, out)
}

fn index_run(case: &Case, root: &Path, out: &Path) -> Output {
    index(case, root, out)
}

#[test]
fn a_local_definition_at_an_anchor_does_not_let_an_outline_past_the_extent() {
    // `f()` lies at 0:12-15; the index gives `wide` the extent 0:0-10, and a local symbol a
    // wider one at the same name range, which the engine does not make an entity of.
    let symbol = "rust-analyzer cargo flow-app 0.1.0 bin/flow-app/probe/wide().";
    let (_case, out) = probe(
        "fn wide() { f(); }\n",
        vec![
            definition(symbol, [0, 3, 7], [0, 0, 10]),
            definition("local 99", [0, 3, 7], [0, 0, 18]),
        ],
    );
    assert_eq!(syntax_state(&out), "present");
    // The engine joined the row, without its outline.
    let row = table(&out, "syntax.jsonl")
        .into_iter()
        .find(|r| r["key"] == "cargo:flow-app:bin/flow-app/probe/wide().")
        .expect("the row of `wide`");
    assert_eq!(row.get("outline"), None);
    let gaps = table(&out, "gaps.jsonl");
    assert!(gaps.iter().any(|g| g["gap"] == "skipped-file"
        && g["file"] == "app/src/probe.rs"
        && g["code"] == "outline-outside-definition"));
    assert!(!gaps.iter().any(|g| g["gap"] == "failed-layer"));
    // Another function keeps its outline.
    let flow = table(&out, "syntax.jsonl")
        .into_iter()
        .find(|r| r["key"] == "cargo:flow-app:bin/flow-app/flow().")
        .expect("the row of `flow`");
    assert!(flow["outline"].is_array());
}

// Files the syntax layer cannot read, through the engine.
#[test]
fn files_the_layer_cannot_read_become_skipped_file_gaps() {
    let (case, root) = rust_flow();
    let files: [(&str, &[u8]); 3] = [
        ("app/src/broken.rs", b"fn broken( {\n"),
        ("app/src/latin.rs", b"fn caf\xe9() {}\n"),
        ("app/src/bom.rs", "\u{feff}fn bom() {}\n".as_bytes()),
    ];
    let mut index = Index::parse_from_bytes(&fs::read(root.join("index.scip")).expect("an index"))
        .expect("SCIP");
    for (path, bytes) in files {
        fs::write(root.join(path), bytes).expect("write");
        index.documents.push(Document {
            relative_path: path.into(),
            language: "rust".into(),
            position_encoding: PositionEncoding::UTF8CodeUnitOffsetFromLineStart.into(),
            ..Default::default()
        });
    }
    fs::write(
        root.join("index.scip"),
        index.write_to_bytes().expect("encodable"),
    )
    .expect("write");
    let out = case.temp.path().join("snapshot");
    ok(&index_run(&case, &root, &out));
    assert_eq!(syntax_state(&out), "present");
    let skipped: Vec<_> = table(&out, "gaps.jsonl")
        .into_iter()
        .filter(|g| g["gap"] == "skipped-file" && g["layer"] == "syntax")
        .map(|g| {
            (
                g["file"].as_str().map(str::to_owned),
                g["code"].as_str().map(str::to_owned),
                g["layer"].clone(),
            )
        })
        .collect();
    let gap = |f: &str, c: &str| (Some(f.to_owned()), Some(c.to_owned()), json!("syntax"));
    assert_eq!(
        skipped,
        [
            gap("app/src/bom.rs", "byte-order-mark"),
            gap("app/src/broken.rs", "parse-failed"),
            gap("app/src/latin.rs", "unreadable"),
        ]
    );
}

#[test]
fn a_closure_s_types_reach_the_snapshot_as_opaque_regions() {
    let symbol = "rust-analyzer cargo flow-app 0.1.0 bin/flow-app/probe/f().";
    let source = "fn f() { let c = |v: ty!()| -> ty!() { id(v) }; }\n";
    let (_case, out) = probe(source, vec![definition(symbol, [0, 3, 4], [0, 0, 49])]);
    assert_eq!(syntax_state(&out), "present");
    let opaque: BTreeSet<_> = table(&out, "gaps.jsonl")
        .into_iter()
        .filter(|g| g["gap"] == "opaque-region" && g["file"] == "app/src/probe.rs")
        .map(|g| (g["range"].to_string(), g["keys"].to_string()))
        .collect();
    let key = json!(["cargo:flow-app:bin/flow-app/probe/f()."]).to_string();
    assert_eq!(
        opaque,
        BTreeSet::from([
            (json!([0, 21, 0, 26]).to_string(), key.clone()),
            (json!([0, 31, 0, 36]).to_string(), key),
        ])
    );
}

/// A source file the adapter cannot read: the syntax layer skips it and the engine, which
/// cannot read it either, records it as unavailable to the base layer; the run succeeds.
#[test]
fn a_file_without_read_permission_is_skipped_by_both_layers() {
    use std::os::unix::fs::PermissionsExt;
    let (case, root) = rust_flow();
    let locked = root.join("app/src/locked.rs");
    fs::write(&locked, "fn locked() {}\n").expect("write");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("chmod");
    if fs::read(&locked).is_ok() {
        println!("skipped: permissions do not bind the super-user, who may read any file");
        return;
    }
    let mut index = Index::parse_from_bytes(&fs::read(root.join("index.scip")).expect("an index"))
        .expect("SCIP");
    index.documents.push(Document {
        relative_path: "app/src/locked.rs".into(),
        language: "rust".into(),
        position_encoding: PositionEncoding::UTF8CodeUnitOffsetFromLineStart.into(),
        ..Default::default()
    });
    fs::write(
        root.join("index.scip"),
        index.write_to_bytes().expect("encodable"),
    )
    .expect("write");
    let out = case.temp.path().join("snapshot");
    let run = index_run(&case, &root, &out);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).expect("chmod");
    ok(&run);
    assert_eq!(syntax_state(&out), "present");
    let about: Vec<Value> = table(&out, "gaps.jsonl")
        .into_iter()
        .filter(|g| g["file"] == "app/src/locked.rs")
        .collect();
    assert_eq!(
        about,
        [
            json!({"gap": "skipped-file", "file": "app/src/locked.rs", "layer": "syntax", "code": "unreadable", "src": "adapter:rust/syntax"}),
            json!({"gap": "source-unavailable", "file": "app/src/locked.rs", "src": "scip:rust-analyzer"}),
        ]
    );
}

/// An outline too deep for the engine's reader is withheld, and only that row loses it.
#[test]
fn an_outline_too_deep_is_withheld_and_the_layer_kept() {
    // Each call of the chain holds the one before it: 70 levels.
    let chain = format!("fn chain() {{ x{}; }}\n", ".m()".repeat(70));
    let width = i32::try_from(chain.len() - 1).expect("short");
    let plain = "fn plain() { f(); }\n".to_owned();
    let (_case, out) = probes(vec![
        (
            "app/src/chain.rs",
            chain,
            vec![definition(
                "rust-analyzer cargo flow-app 0.1.0 bin/flow-app/chain/chain().",
                [0, 3, 8],
                [0, 0, width],
            )],
        ),
        (
            "app/src/plain.rs",
            plain,
            vec![definition(
                "rust-analyzer cargo flow-app 0.1.0 bin/flow-app/plain/plain().",
                [0, 3, 8],
                [0, 0, 19],
            )],
        ),
    ]);
    assert_eq!(syntax_state(&out), "present");
    let rows = table(&out, "syntax.jsonl");
    let row = |key: &str| {
        rows.iter()
            .find(|r| r["key"] == key)
            .unwrap_or_else(|| panic!("no row {key}"))
            .clone()
    };
    assert_eq!(
        row("cargo:flow-app:bin/flow-app/chain/chain().").get("outline"),
        None
    );
    assert!(row("cargo:flow-app:bin/flow-app/plain/plain().")["outline"].is_array());
    let skipped: Vec<_> = table(&out, "gaps.jsonl")
        .into_iter()
        .filter(|g| g["gap"] == "skipped-file" && g["layer"] == "syntax")
        .collect();
    assert_eq!(
        skipped,
        [
            json!({"gap": "skipped-file", "file": "app/src/chain.rs", "layer": "syntax", "code": "outline-too-deep", "src": "adapter:rust/syntax"})
        ]
    );
}
