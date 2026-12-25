use super::*;

#[test]
fn instruction_count_uses_distinct_written_references() {
    let ir = IR.replace(CALL, &format!("{CALL}\n{}", CALL.replace("%_0", "%second")));
    let mut idx = index();
    let doc = &mut idx.documents[0];
    let repeated = doc.occurrences.last().unwrap().clone();
    doc.occurrences.push(repeated);
    check(&run(&ir, SOURCE, &idx), 0, Some("uncorroborated"));
    check(&run(IR, SOURCE, &idx), 1, None);
    check(
        &run(IR, &SOURCE.replace("leaf()\n", "leaf  \n"), &idx),
        0,
        Some("uncorroborated"),
    );
    check(
        &run(
            IR,
            &SOURCE.replace("leaf()\n", "leaf::<Vec<Vec<u32>>>()\n"),
            &idx,
        ),
        1,
        None,
    );
}

#[test]
fn utf8_debug_and_index_columns_become_character_columns() {
    let result = variant(
        "/*한*/ fn leaf() {}\n/*é*/ fn caller() {\n/*한글*/ §leaf();\n}",
        "caller",
    );
    check(&result, 1, None);
    let row = &result.evidence[0];
    assert_eq!(
        (
            row.caller.col,
            row.callee.col,
            row.site.as_ref().unwrap().col
        ),
        (Some(9), Some(9), Some(7))
    );
}

#[test]
fn repeated_and_conflicting_definition_places() {
    for end in ["caller().", "leaf()."] {
        for conflict in [false, true] {
            let mut idx = index();
            let doc = &mut idx.documents[0];
            let mut other = doc
                .occurrences
                .iter()
                .find(|o| o.symbol_roles & 1 != 0 && o.symbol.ends_with(end))
                .unwrap()
                .clone();
            if conflict {
                let mut info = doc
                    .symbols
                    .iter()
                    .find(|s| s.symbol == other.symbol)
                    .unwrap()
                    .clone();
                other.symbol.push_str("other.");
                info.symbol.clone_from(&other.symbol);
                "other".clone_into(&mut info.display_name);
                doc.symbols.push(info);
            }
            doc.occurrences.push(other);
            check(
                &run(IR, SOURCE, &idx),
                usize::from(!conflict),
                conflict.then_some("uncorroborated"),
            );
        }
    }
    for reverse in [false, true] {
        let mut idx = index();
        let doc = &mut idx.documents[0];
        let mut caller = doc
            .occurrences
            .iter()
            .find(|o| o.symbol.ends_with("caller()."))
            .unwrap()
            .clone();
        caller.enclosing_range.clear();
        caller.typed_enclosing_range = None;
        doc.occurrences.push(caller);
        if reverse {
            doc.occurrences.reverse();
        }
        check(&run(IR, SOURCE, &idx), 1, None);
    }
}

#[test]
fn occurrence_ranges_must_be_valid_in_the_preferred_encoding() {
    use scip::types::{SingleLineRange, occurrence::Typed_range};
    for (typed, legacy, ok) in [(7, 50, true), (50, 7, false)] {
        let mut idx = index();
        let def = idx.documents[0]
            .occurrences
            .iter_mut()
            .find(|o| o.symbol_roles & 1 != 0 && o.symbol.ends_with("leaf()."))
            .unwrap();
        def.typed_range = Some(Typed_range::SingleLineRange(SingleLineRange {
            line: 0,
            start_character: typed,
            end_character: typed + 4,
            ..Default::default()
        }));
        def.range = vec![0, legacy, legacy + 4];
        check(
            &run(IR, SOURCE, &idx),
            usize::from(ok),
            (!ok).then_some("uncorroborated"),
        );
    }
    let mut idx = index();
    let doc = &mut idx.documents[0];
    let def = doc
        .occurrences
        .iter_mut()
        .find(|o| o.symbol_roles & 1 != 0 && o.symbol.ends_with("leaf()."))
        .unwrap();
    let valid = def.clone();
    def.typed_enclosing_range = None;
    def.enclosing_range = vec![
        0,
        0,
        i32::try_from(SOURCE.lines().next().unwrap().len() + 1).unwrap(),
    ];
    check(&run(IR, SOURCE, &idx), 0, Some("uncorroborated"));
    idx.documents[0].occurrences.push(valid);
    check(&run(IR, SOURCE, &idx), 1, None);
}

#[test]
fn references_must_have_a_unique_innermost_enclosing_function() {
    let mut idx = index();
    let doc = &mut idx.documents[0];
    let mut outer = doc
        .occurrences
        .iter()
        .find(|o| o.symbol.ends_with("caller()."))
        .unwrap()
        .clone();
    let mut info = doc
        .symbols
        .iter()
        .find(|s| s.symbol == outer.symbol)
        .unwrap()
        .clone();
    info.symbol.push_str("outer().");
    "outer".clone_into(&mut info.display_name);
    outer.symbol.clone_from(&info.symbol);
    outer.typed_range = None;
    outer.range = vec![0, 0, 3];
    outer.typed_enclosing_range = None;
    outer.enclosing_range = vec![0, 0, 3, 1];
    doc.symbols.push(info);
    doc.occurrences.push(outer);
    check(&run(IR, SOURCE, &idx), 1, None);
    idx.documents[0]
        .occurrences
        .last_mut()
        .unwrap()
        .enclosing_range = vec![0, 0, 2, 8];
    check(&run(IR, SOURCE, &idx), 0, Some("uncorroborated"));
}

#[test]
fn two_instructions_with_two_references_in_one_body_are_both_kept() {
    let source = SOURCE.replace("    leaf()", "    leaf()+leaf()");
    let mut idx = index();
    let doc = &mut idx.documents[0];
    let mut second = doc
        .occurrences
        .iter()
        .find(|o| o.symbol.ends_with("leaf().") && o.symbol_roles & 1 == 0)
        .unwrap()
        .clone();
    second.typed_range = None;
    second.range = vec![2, 11, 15];
    doc.occurrences.push(second);
    let ir = IR.replace(
        CALL,
        &format!(
            "{CALL}\n{}",
            CALL.replace("%_0", "%second").replace("!19", "!21")
        ),
    ) + "\n!21 = !DILocation(line: 3, column: 12, scope: !17)\n";
    let result = run(&ir, &source, &idx);
    check(&result, 2, None);
    let mut columns: Vec<_> = result
        .evidence
        .iter()
        .map(|r| r.site.as_ref().unwrap().col.unwrap())
        .collect();
    columns.sort_unstable();
    assert_eq!(columns, [4, 11]);
}

#[test]
fn positions_within_utf8_characters_and_outside_the_owner_are_rejected() {
    let text = SOURCE.replace("    leaf()", "é; leaf()");
    // Four bytes precede leaf in both versions. Byte column two splits the first character.
    check(
        &run(
            &IR.replace(SITE, &SITE.replace("column: 5", "column: 2")),
            &text,
            &index(),
        ),
        0,
        Some("uncorroborated"),
    );
    let mut idx = index();
    let leaf = idx.documents[0]
        .occurrences
        .iter_mut()
        .find(|o| o.symbol_roles & 1 != 0 && o.symbol.ends_with("leaf()."))
        .unwrap();
    leaf.typed_range = None;
    leaf.range = vec![0, 3, 6];
    check(
        &run(IR, &SOURCE.replacen("pub", "/*é*/", 1), &idx),
        0,
        Some("uncorroborated"),
    );
    let text = SOURCE.replace("    leaf()\n}", "    leaf() } ");
    let mut idx = index();
    let caller = idx.documents[0]
        .occurrences
        .iter_mut()
        .find(|o| o.symbol.ends_with("caller()."))
        .unwrap();
    caller.typed_enclosing_range = None;
    caller.enclosing_range = vec![1, 0, 2, 12];
    check(
        &run(
            &IR.replace(SITE, &SITE.replace("column: 5", "column: 14")),
            &text,
            &idx,
        ),
        0,
        Some("uncorroborated"),
    );
}

#[test]
fn references_in_different_innermost_functions_cannot_share_an_instruction() {
    let text = SOURCE.replace("    leaf()", "    fn inner() { leaf(); } leaf()");
    let mut idx = index();
    let doc = &mut idx.documents[0];
    let mut nested = doc
        .occurrences
        .iter()
        .find(|o| o.symbol.ends_with("caller()."))
        .unwrap()
        .clone();
    let mut info = doc
        .symbols
        .iter()
        .find(|s| s.symbol == nested.symbol)
        .unwrap()
        .clone();
    info.symbol.push_str("inner().");
    "inner".clone_into(&mut info.display_name);
    nested.symbol.clone_from(&info.symbol);
    nested.typed_range = None;
    nested.range = vec![2, 7, 12];
    nested.typed_enclosing_range = None;
    nested.enclosing_range = vec![2, 4, 26];
    let call = doc
        .occurrences
        .iter_mut()
        .find(|o| o.symbol_roles & 1 == 0 && o.symbol.ends_with("leaf()."))
        .unwrap();
    call.typed_range = None;
    call.range = vec![2, 17, 21];
    let mut other = call.clone();
    other.range = vec![2, 27, 31];
    doc.occurrences.extend([nested, other]);
    doc.symbols.push(info);
    check(
        &run(
            &IR.replace(SITE, &SITE.replace("column: 5", "column: 28")),
            &text,
            &idx,
        ),
        0,
        Some("uncorroborated"),
    );
}

#[test]
fn indexed_columns_use_each_documents_declared_unit() {
    use scip::types::PositionEncoding::*;
    let (ir, source, base) = variant_inputs(
        "/*🐈*/ fn leaf() {}\n/*🐈*/ fn caller() {\n/*🐈*/ §leaf();\n}",
        "caller",
    );
    for (encoding, shorter) in [
        (UTF8CodeUnitOffsetFromLineStart, 0),
        (UTF16CodeUnitOffsetFromLineStart, 2),
        (UTF32CodeUnitOffsetFromLineStart, 3),
    ] {
        let mut idx = base.clone();
        let doc = &mut idx.documents[0];
        doc.position_encoding = encoding.into();
        for o in &mut doc.occurrences {
            for col in &mut o.range[1..] {
                *col -= shorter;
            }
            if o.symbol_roles & 1 != 0 && o.enclosing_range[2] == 0 {
                o.enclosing_range[3] -= shorter;
            }
        }
        let result = run(&ir, &source, &idx);
        check(&result, 1, None);
        assert_eq!(result.evidence[0].site.as_ref().unwrap().col, Some(6));
        assert_eq!(result.evidence[0].callee.col, Some(9));
    }
    let mut idx = base;
    idx.documents[0].position_encoding = UnspecifiedPositionEncoding.into();
    check(&run(&ir, &source, &idx), 0, Some("uncorroborated"));
}

#[test]
fn checksummed_compile_unit_suffix_is_not_stripped() {
    let dir = tempdir().unwrap();
    let root = plain_path(dir.path().canonicalize().unwrap());
    let path = root.join("code/@");
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("unit"), b"source").unwrap();
    let ir = IR
        .replace("src/lib.rs/@/rows.e49e8bfc74d1a7ca-cgu.0", "code/@/unit")
        .replace("file: !9, line: 1", "file: !7, line: 1")
        .replace("@ROOT@", &in_ir(&root));
    let module = Module::read(&ir).unwrap();
    let (_, unit) = module
        .files()
        .find(|(_, file)| file.filename == "code/@/unit")
        .unwrap();
    let mut files = RootFiles::new(&root);
    assert!(files.get(unit).is_none());
    assert_eq!(
        files
            .get(&File {
                md5: Some(checksum(b"source")),
                ..unit.clone()
            })
            .unwrap()
            .path,
        "code/@/unit"
    );
}

#[test]
fn an_innermost_function_does_not_disambiguate_equal_outer_extents() {
    let mut idx = index();
    let doc = &mut idx.documents[0];
    let caller = doc
        .occurrences
        .iter()
        .find(|o| o.symbol.ends_with("caller()."))
        .unwrap()
        .clone();
    let info = doc
        .symbols
        .iter()
        .find(|s| s.symbol == caller.symbol)
        .unwrap()
        .clone();
    for (i, name) in ["outer", "other"].iter().enumerate() {
        let mut symbol = info.clone();
        symbol.symbol = symbol.symbol.replace("caller", name);
        let mut def = caller.clone();
        def.symbol.clone_from(&symbol.symbol);
        def.typed_range = None;
        def.typed_enclosing_range = None;
        let col = i32::try_from(i).unwrap();
        def.range = vec![0, col, col + 1];
        def.enclosing_range = vec![0, 0, 3, 1];
        doc.occurrences.push(def);
        doc.symbols.push(symbol);
    }
    check(&run(IR, SOURCE, &idx), 0, Some("uncorroborated"));
}

#[test]
fn instruction_positions_at_the_end_of_an_item_are_outside_it() {
    for (line, ok) in [(" leaf(); }", false), (" fn nested() {} leaf();", true)] {
        let source = format!(
            "pub fn leaf() {{}}\nfn caller() {{\n{line}{}",
            if ok { "\n}" } else { "" }
        );
        let marked = source.replacen("leaf();", "§leaf();", 1);
        let (ir, source, idx) = variant_inputs(&marked, "caller");
        let loc = ir.lines().find(|s| s.starts_with("!19 =")).unwrap();
        let col = if ok {
            line.find('}').unwrap() + 2
        } else {
            line.len() + 1
        };
        let module = ir.replace(
            loc,
            &format!("!19 = !DILocation(line: 3, column: {col}, scope: !17)"),
        );
        check(
            &run(&module, &source, &idx),
            usize::from(ok),
            (!ok).then_some("uncorroborated"),
        );
    }
}
