use super::*;

// What the layer cannot process is reported, not lost.

/// A definition occurrence: symbol, name range `[line, start, end]` in bytes, enclosing range.
fn definition(symbol: &str, name: [i32; 3], enclosing: &[i32]) -> scip::types::Occurrence {
    scip::types::Occurrence {
        symbol: symbol.to_owned(),
        symbol_roles: scip::types::SymbolRole::Definition as i32,
        range: name.to_vec(),
        enclosing_range: enclosing.to_vec(),
        ..Default::default()
    }
}

fn skipped(layer: &syntax::Layer) -> Vec<(&str, &str)> {
    layer
        .skipped
        .iter()
        .map(|s| (s.file.as_str(), s.code.as_str()))
        .collect()
}

/// Whether permissions bind this process; they do not for the super-user.
#[cfg(unix)]
fn permissions_bind(dir: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let probe = dir.join("probe");
    std::fs::write(&probe, "x").expect("write");
    std::fs::set_permissions(&probe, std::fs::Permissions::from_mode(0o000)).expect("chmod");
    let binds = std::fs::read(&probe).is_err();
    std::fs::remove_file(&probe).expect("rm");
    if !binds {
        println!("skipped: permissions do not bind the super-user, who may read any file");
    }
    binds
}

#[test]
fn files_that_cannot_be_processed_are_listed_and_the_rest_is_kept() {
    let temp = tempfile::tempdir().expect("a directory");
    let root = temp.path().join("root");
    std::fs::create_dir_all(root.join("src")).expect("mkdir");
    let root = plain_path(root.canonicalize().expect("resolved"));
    let write = |path: &str, bytes: &[u8]| std::fs::write(root.join(path), bytes).expect("write");
    write("src/good.rs", b"pub fn good() {}\n");
    write("src/broken.rs", b"fn broken( {\n");
    write("src/latin.rs", b"fn caf\xe9() {}\n");
    write("src/bom.rs", "\u{feff}fn bom() {}\n".as_bytes());
    write("src/locked.rs", b"fn locked() {}\n");
    write("src/notes.txt", b"not rust\n");
    std::fs::write(temp.path().join("outside.rs"), "fn outside( {\n").expect("write");
    // Only Unix has a link that needs no privilege and a mode that forbids reading.
    #[cfg(unix)]
    let lock = {
        use std::os::unix::fs::{PermissionsExt, symlink};
        symlink(temp.path().join("outside.rs"), root.join("src/escape.rs")).expect("link");
        let lock = permissions_bind(&root);
        if lock {
            let forbidden = std::fs::Permissions::from_mode(0o000);
            std::fs::set_permissions(root.join("src/locked.rs"), forbidden).expect("chmod");
        }
        lock
    };
    #[cfg(not(unix))]
    let lock = false;
    let paths = [
        "src/good.rs",
        "src/broken.rs",
        "src/latin.rs",
        "src/bom.rs",
        "src/locked.rs",
        "src/notes.txt",
        "src/escape.rs",
        "/abs/broken.rs",
        "src/../src/broken.rs",
        "src/good.rs",
    ];
    let index = index_of(paths.iter().map(|p| document(p, vec![])).collect());
    let layer = syntax::layer(&root, &index);
    let mut expected = vec![
        ("src/bom.rs", "byte-order-mark"),
        ("src/broken.rs", "parse-failed"),
        ("src/latin.rs", "unreadable"),
    ];
    if lock {
        expected.push(("src/locked.rs", "unreadable"));
    } else {
        // Readable, so it gives its row.
        expected.sort_unstable();
    }
    assert_eq!(skipped(&layer), expected);
    let anchors: Vec<_> = layer
        .rows
        .iter()
        .map(|r| (r.anchor.file.as_str(), r.anchor.line))
        .collect();
    let mut want = vec![("src/good.rs", 0)];
    if !lock {
        want.push(("src/locked.rs", 0));
    }
    assert_eq!(
        anchors, want,
        "one row per readable file, a document listed twice read once"
    );
}

/// A file with two functions whose outlines are one call each, and its index.
fn two_functions(narrow: &[&[i32]]) -> syntax::Layer {
    let temp = tempfile::tempdir().expect("a directory");
    let root = plain_path(temp.path().canonicalize().expect("resolved"));
    // line 0: fn wide() { f(); }       line 1: fn other() { g(); }
    std::fs::write(
        root.join("a.rs"),
        "fn wide() { f(); }\nfn other() { g(); }\n",
    )
    .expect("write");
    let mut occurrences: Vec<_> = narrow
        .iter()
        .map(|enclosing| definition("s m p 1 wide().", [0, 3, 7], enclosing))
        .collect();
    occurrences.push(definition("s m p 1 other().", [1, 3, 8], &[1, 0, 19]));
    syntax::layer(&root, &index_of(vec![document("a.rs", occurrences)]))
}

#[test]
fn an_outline_outside_the_index_extent_is_withheld_and_reported() {
    // `f()` lies at 0:12-15; an extent that ends at 0:10 does not hold it.
    let narrow: &[i32] = &[0, 0, 10];
    let wide: &[i32] = &[0, 0, 18];
    let past_the_file: &[i32] = &[0, 0, 9, 0];
    let outlined = |layer: &syntax::Layer| -> Vec<bool> {
        layer.rows.iter().map(|r| r.outline.is_some()).collect()
    };

    let layer = two_functions(&[narrow]);
    assert_eq!(outlined(&layer), [false, true]);
    assert_eq!(skipped(&layer), [("a.rs", "outline-outside-definition")]);
    assert!(
        layer.notes.iter().any(|n| n.contains("wide")),
        "{:?}",
        layer.notes
    );

    // Two observations of one definition: the greater extent counts, in either order.
    for order in [[narrow, wide], [wide, narrow]] {
        let layer = two_functions(&order);
        assert_eq!(outlined(&layer), [true, true], "{order:?}");
        assert_eq!(skipped(&layer), [], "{order:?}");
    }
    // An observation that cannot be converted is dropped, as the engine drops it.
    for order in [[narrow, past_the_file], [past_the_file, narrow]] {
        let layer = two_functions(&order);
        assert_eq!(outlined(&layer), [false, true], "{order:?}");
        assert_eq!(
            skipped(&layer),
            [("a.rs", "outline-outside-definition")],
            "{order:?}"
        );
    }
    // Without an enclosing range, only the nesting rules apply.
    let layer = two_functions(&[&[]]);
    assert_eq!(outlined(&layer), [true, true]);
}

/// `fn chain() { x.m().m()…; }` with `n` calls, each holding the one before it.
fn chain(n: usize) -> String {
    format!("fn chain() {{ x{}; }}\n", ".m()".repeat(n))
}

#[test]
fn an_outline_deeper_than_32_is_withheld_and_reported() {
    let temp = tempfile::tempdir().expect("a directory");
    let root = plain_path(temp.path().canonicalize().expect("resolved"));
    for (file, n) in [("a.rs", 70), ("b.rs", 32), ("c.rs", 33)] {
        std::fs::write(root.join(file), chain(n)).expect("write");
    }
    std::fs::write(root.join("d.rs"), "fn plain() { f(); }\n").expect("write");
    let index = index_of(
        ["a.rs", "b.rs", "c.rs", "d.rs"]
            .iter()
            .map(|f| document(f, vec![]))
            .collect(),
    );
    let layer = syntax::layer(&root, &index);
    let outlined: Vec<_> = layer
        .rows
        .iter()
        .map(|r| (r.anchor.file.as_str(), r.outline.is_some()))
        .collect();
    assert_eq!(
        outlined,
        [
            ("a.rs", false),
            ("b.rs", true),
            ("c.rs", false),
            ("d.rs", true)
        ]
    );
    assert_eq!(
        skipped(&layer),
        [("a.rs", "outline-too-deep"), ("c.rs", "outline-too-deep")]
    );
}

#[test]
fn arguments_that_alone_make_an_outline_too_deep_are_left_out() {
    let temp = tempfile::tempdir().expect("a directory");
    let root = plain_path(temp.path().canonicalize().expect("resolved"));
    let source = |n| format!("fn a() {{ vec![x{}]; }}\n", ".m()".repeat(n));
    let mut documents = Vec::new();
    for (file, n) in [("a.rs", 31), ("b.rs", 32)] {
        std::fs::write(root.join(file), source(n)).expect("write");
        let name = scip::types::Occurrence {
            symbol: "rust-analyzer cargo alloc https://github.com/rust-lang/rust/library/alloc \
                     lib/macros/vec!"
                .to_owned(),
            range: vec![0, 9, 12],
            ..Default::default()
        };
        let mut document = document(file, vec![name]);
        document.position_encoding =
            scip::types::PositionEncoding::UTF8CodeUnitOffsetFromLineStart.into();
        documents.push(document);
    }
    let layer = syntax::layer(&root, &index_of(documents));
    assert_eq!(skipped(&layer), []);
    let read: Vec<_> = layer
        .rows
        .iter()
        .map(|row| outline(row)[0]["children"].is_array())
        .collect();
    assert_eq!(read, [true, false]);
}

#[test]
fn item_position_macros_in_source_strings_go_to_the_innermost_owner() {
    let outlines = |source: &str| -> Vec<(u32, u32, Option<Value>)> {
        syntax::rows("a.rs", source)
            .expect("parses")
            .into_iter()
            .map(|r| {
                let o = r
                    .outline
                    .map(|o| serde_json::to_value(o).expect("serialisable"));
                (r.anchor.line, r.anchor.col.expect("a column"), o)
            })
            .collect()
    };
    // A trait inside a function owns its macro; the function does not.
    assert_eq!(
        outlines("fn f() { trait T { m! {} } }"),
        [
            (0, 3, Some(json!([]))),
            (0, 15, Some(json!([leaf("opaque", Some("m!"), 0, 19, 24)])))
        ]
    );
    // An impl block inside an inline module: the module.
    assert_eq!(
        outlines("mod a { impl S { m! {} } }"),
        [(0, 4, Some(json!([leaf("opaque", Some("m!"), 0, 17, 22)])))]
    );
    // An extern block at file scope: the file's module.
    assert_eq!(
        outlines("extern \"C\" { m!(); }"),
        [(0, 0, Some(json!([leaf("opaque", Some("m!"), 0, 13, 17)])))]
    );
    // The initializer of a constant has no outline, so its macro gives no node.
    assert_eq!(
        outlines("const X: () = { impl S { m! {} } };"),
        [(0, 6, None)]
    );
    assert_eq!(outlines("static Y: () = { m! {} };"), [(0, 7, None)]);
    // An impl block inside a function: the function, nested by position.
    assert_eq!(
        outlines("fn f() { if x { impl S { m! {} } } }"),
        [(
            0,
            3,
            Some(json!([node(
                "branch",
                Some("if"),
                0,
                9,
                34,
                None,
                vec![leaf("opaque", Some("m!"), 0, 25, 30)]
            )]))
        )]
    );
    // An item syn keeps as raw tokens, inside a body.
    assert_eq!(
        outlines("fn f() { macro m() {} }"),
        [(
            0,
            3,
            Some(json!([leaf("opaque", Some("verbatim"), 0, 9, 21)]))
        )]
    );
}

#[test]
fn extract_writes_the_rows_and_gives_the_result_entry() {
    use gosanja_schema::contract::{LayerStatus, SyntaxLine};
    let root = fixture();
    let out = tempfile::tempdir().expect("a directory");
    let entry =
        syntax::extract(&root, out.path(), &index(&root.join("index.scip"))).expect("written");
    assert_eq!(
        (entry.status, entry.diagnostics, entry.skipped),
        (LayerStatus::Ok, None, None)
    );
    let written: Vec<SyntaxLine> = std::fs::read_to_string(out.path().join("syntax.jsonl"))
        .expect("syntax.jsonl")
        .lines()
        .map(|l| serde_json::from_str(l).expect("a row"))
        .collect();
    let layer = flow_layer();
    let expected: Vec<_> = layer
        .rows
        .into_iter()
        .map(SyntaxLine::Fact)
        .chain(layer.tokens)
        .collect();
    assert_eq!(written, expected);
}

#[test]
fn a_local_definition_at_the_anchor_does_not_hide_the_extent() {
    // The engine makes no entity of a local symbol, so the function's narrow extent is the
    // one it checks the outline against.
    let temp = tempfile::tempdir().expect("a directory");
    let root = plain_path(temp.path().canonicalize().expect("resolved"));
    std::fs::write(root.join("a.rs"), "fn wide() { f(); }\n").expect("write");
    // Nor of a parameter, whose descriptor ends in `)`.
    for other in ["local 1", "s m p 1 wide().(x)"] {
        for order in [true, false] {
            let mut occurrences = vec![
                definition("s m p 1 wide().", [0, 3, 7], &[0, 0, 10]),
                definition(other, [0, 3, 7], &[0, 0, 18]),
            ];
            if !order {
                occurrences.reverse();
            }
            let layer = syntax::layer(&root, &index_of(vec![document("a.rs", occurrences)]));
            assert_eq!(layer.rows[0].outline, None, "{other} {order}");
            assert_eq!(
                skipped(&layer),
                [("a.rs", "outline-outside-definition")],
                "{other} {order}"
            );
        }
    }
}

#[test]
fn a_closure_s_parameter_and_return_types_are_part_of_its_outline() {
    let ty = |start| leaf("opaque", Some("ty!"), 0, start, start + 5);
    assert_eq!(
        outline(&only_row(
            "fn f() { let c = |v: ty!()| -> ty!() { id(v) }; }"
        )),
        json!([named(
            node(
                "closure",
                Some("closure"),
                0,
                17,
                46,
                None,
                vec![ty(21), ty(31), call(0, 39, 44, Some((39, 41)), vec![]),]
            ),
            [0, 13, 0, 14]
        )])
    );
    assert_eq!(
        outline(&only_row(
            "fn f() { let c = async |v: ty!()| -> ty!() { id(v) }; }"
        )),
        json!([named(
            node(
                "closure",
                Some("closure"),
                0,
                17,
                52,
                None,
                vec![ty(27), ty(37), call(0, 45, 50, Some((45, 47)), vec![]),]
            ),
            [0, 13, 0, 14]
        )])
    );
}

#[test]
fn only_closures_directly_bound_to_an_identifier_have_names() {
    let row = only_row(concat!(
        "fn f() {\n",
        "    let plain = || {};\n",
        "    let mut typed: fn() = || {};\n",
        "    typed = || {};\n",
        "    let (tuple,) = (|| {},);\n",
        "    let _ = || {};\n",
        "    let future = async {};\n",
        "}",
    ));
    let names: Vec<_> = row
        .outline
        .unwrap()
        .into_iter()
        .map(|node| node.name)
        .collect();
    assert_eq!(
        names,
        [
            Some(Range([1, 8, 1, 13])),
            Some(Range([2, 12, 2, 17])),
            None,
            None,
            None,
            None
        ]
    );
}

// The forms in which an index gives ranges: typed fields, single-line or multi-line, before
// the legacy integer arrays of three or four elements, for name and enclosing range alike.

fn single(line: i32, start: i32, end: i32) -> scip::types::SingleLineRange {
    scip::types::SingleLineRange {
        line,
        start_character: start,
        end_character: end,
        ..Default::default()
    }
}

fn multi(sl: i32, sc: i32, el: i32, ec: i32) -> scip::types::MultiLineRange {
    scip::types::MultiLineRange {
        start_line: sl,
        start_character: sc,
        end_line: el,
        end_character: ec,
        ..Default::default()
    }
}

/// The layer of one file `a.rs` with `text`, indexed by `occurrences`; whether the outline of
/// its first row was withheld for lying outside the extent.
fn withheld(text: &str, occurrences: Vec<scip::types::Occurrence>) -> bool {
    let temp = tempfile::tempdir().expect("a directory");
    let root = plain_path(temp.path().canonicalize().expect("resolved"));
    std::fs::write(root.join("a.rs"), text).expect("write");
    let layer = syntax::layer(&root, &index_of(vec![document("a.rs", occurrences)]));
    let out = layer.rows[0].outline.is_none();
    assert_eq!(
        skipped(&layer),
        if out {
            vec![("a.rs", "outline-outside-definition")]
        } else {
            vec![]
        }
    );
    out
}

#[test]
fn every_range_form_of_the_index_is_read_and_typed_fields_come_first() {
    use scip::types::occurrence::{Typed_enclosing_range, Typed_range};
    const ONE: &str = "fn wide() { f(); }\n"; // f() at 0:12-15
    const THREE: &str = "fn wide() {\n    f();\n}\n"; // f() at 1:4-7
    let symbol = "s m p 1 wide().";
    let typed = |name: Typed_range, enclosing: Option<Typed_enclosing_range>| {
        let mut o = definition(symbol, [0, 0, 0], &[]);
        o.range = Vec::new();
        o.typed_range = Some(name);
        o.typed_enclosing_range = enclosing;
        o
    };
    // Typed single-line name and enclosing range: the narrow extent counts.
    let narrow_one = Typed_enclosing_range::SingleLineEnclosingRange(single(0, 0, 10));
    assert!(withheld(
        ONE,
        vec![typed(
            Typed_range::SingleLineRange(single(0, 3, 7)),
            Some(narrow_one.clone())
        )]
    ));
    // Typed multi-line name and enclosing range.
    let narrow_three = Typed_enclosing_range::MultiLineEnclosingRange(multi(0, 0, 1, 4));
    assert!(withheld(
        THREE,
        vec![typed(
            Typed_range::MultiLineRange(multi(0, 3, 0, 7)),
            Some(narrow_three)
        )]
    ));
    let wide_three = Typed_enclosing_range::MultiLineEnclosingRange(multi(0, 0, 2, 1));
    assert!(!withheld(
        THREE,
        vec![typed(
            Typed_range::MultiLineRange(multi(0, 3, 0, 7)),
            Some(wide_three)
        )]
    ));
    // Legacy: three elements for the name, four for a multi-line enclosing range.
    assert!(withheld(
        THREE,
        vec![definition(symbol, [0, 3, 7], &[0, 0, 1, 4])]
    ));
    assert!(!withheld(
        THREE,
        vec![definition(symbol, [0, 3, 7], &[0, 0, 2, 1])]
    ));
    // Typed fields win over the legacy arrays of the same occurrence.
    let mut both = definition(symbol, [0, 3, 7], &[0, 0, 18]);
    both.typed_enclosing_range = Some(narrow_one);
    assert!(withheld(ONE, vec![both]));
    let mut both = definition(symbol, [1, 0, 2], &[0, 0, 10]);
    both.typed_range = Some(Typed_range::SingleLineRange(single(0, 3, 7)));
    assert!(
        withheld(ONE, vec![both]),
        "the typed name puts it at the anchor"
    );
}

#[test]
fn a_definition_without_an_enclosing_range_still_takes_part_in_the_lookup() {
    // Two symbols defined at the anchor make it ambiguous, as in the engine, even when one has
    // no enclosing range; then only the nesting rules apply.
    const ONE: &str = "fn wide() { f(); }\n";
    assert!(!withheld(
        ONE,
        vec![
            definition("s m p 1 wide().", [0, 3, 7], &[]),
            definition("s m p 1 other().", [0, 3, 7], &[0, 0, 10]),
        ]
    ));
}

#[test]
fn a_reference_at_the_anchor_is_not_a_definition() {
    const ONE: &str = "fn wide() { f(); }\n";
    let mut reference = definition("s m p 1 elsewhere().", [0, 3, 7], &[0, 0, 18]);
    reference.symbol_roles = 0;
    assert!(withheld(
        ONE,
        vec![
            definition("s m p 1 wide().", [0, 3, 7], &[0, 0, 10]),
            reference
        ]
    ));
}

#[test]
fn a_macro_with_a_name_after_the_bang_is_an_invocation_unless_it_is_macro_rules() {
    let rows = syntax::rows("a.rs", "foo! bar { }\n").expect("parses");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(
        (rows[0].anchor.line, rows[0].anchor.col),
        (0, Some(0)),
        "the file's module"
    );
    assert_eq!(
        outline(&rows[0]),
        json!([leaf("opaque", Some("foo!"), 0, 0, 12)])
    );
}

#[test]
fn patterns_and_types_kept_as_raw_tokens_are_verbatim_nodes() {
    // syn keeps a `box` pattern and a `dyn*` type as raw tokens.
    assert_eq!(
        outline(&only_row("fn f() { let box y = b; }")),
        json!([leaf("opaque", Some("verbatim"), 0, 13, 18)])
    );
    assert_eq!(
        outline(&only_row("fn f() { let p: dyn* T = x; }")),
        json!([leaf("opaque", Some("verbatim"), 0, 16, 22)])
    );
}
