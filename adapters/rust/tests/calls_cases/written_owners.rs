use super::*;

#[test]
fn written_attributes_and_signatures_control_both_ends() {
    for (before, after, allowed) in [
        ("#[inline]", "", true),
        ("#[cfg(unix)]", "", true),
        ("#[unsafe(no_mangle)]", "", true),
        ("#[cfg_attr(unix, inline, allow(dead_code))]", "", true),
        ("#[test]", "", false),
        ("#[rustfmt::skip]", "", false),
        ("#[user_attribute]", "", false),
        ("#[cfg_attr(any(), cfg_attr(unix, generate))]", "", false),
        ("#[generate] impl T {", "}", false),
        ("fn other() {} ", "", false),
        ("m!(); ", "", false),
        ("macro_rules! m { () => {} } ", "", false),
        ("#[derive(Clone)] struct T; ", "", false),
        ("#[derive(Clone)]\nstruct T { field:u8 } ", "", false),
    ] {
        let text = format!(
            "pub fn leaf() -> u32 {{ 1 }}\n{before}fn caller() {{\n    §leaf();\n}}{after}"
        );
        check(
            &variant(&text, "caller"),
            usize::from(allowed),
            (!allowed).then_some("uncorroborated"),
        );
    }
}

#[test]
fn source_item_owns_site_and_anonymous_scope() {
    for (body, scope, allowed) in [
        ("m!(§leaf())", "caller", true),
        ("let f = || §leaf();", "{closure#0}", true),
        ("let f = async { §leaf() };", "{async_block#0}", true),
        ("let f = async || §leaf();", "{async_closure#0}", true),
        ("m!(|| §leaf());", "{closure#0}", false),
        ("fn inner() { §leaf(); }", "caller", false),
        ("const C:u32 = §leaf();", "caller", false),
        ("static S:u32 = §leaf();", "caller", false),
        ("macro_rules! m { () => { §leaf() } }", "caller", false),
        (
            "#[derive(Clone)]\nstruct T { a: [u32; §leaf()] }",
            "caller",
            false,
        ),
        ("fn inner() {} let f = || §leaf();", "{closure#0}", false),
        ("let x = §leaf::<u8>();", "caller<u8>", true),
        ("let x = 1 §+ 2;", "caller", true),
    ] {
        let text = format!("pub fn leaf() -> u32 {{ 1 }}\nfn caller() {{\n{body}\n}}");
        check(
            &variant(&text, scope),
            usize::from(allowed),
            (!allowed).then_some("uncorroborated"),
        );
    }
}

#[test]
fn generic_instances_inlined_sites_and_namespace_aliases_keep_source_identity() {
    let definition = IR
        .lines()
        .find(|s| s.starts_with("define i32") && s.contains("6caller"))
        .unwrap();
    let sub = IR.lines().find(|s| s.starts_with("!17 =")).unwrap();
    let instance = definition
        .replace("6caller", "7caller2")
        .replace("!17", "!21");
    let ir = IR.replace(
        sub,
        &sub.replace("name: \"caller\"", "name: \"caller<u8>\""),
    ) + &format!(
        "\n{instance}\nstart:\n{}\n  ret i32 %_0\n}}\n{}\n!22 = !DILocation(line: 3, column: 5, scope: !21)\n",
        CALL.replace("!19", "!22"),
        sub.replace("!17 =", "!21 =")
            .replace("6caller", "7caller2")
            .replace("name: \"caller\"", "name: \"caller<char>\"")
    );
    check(&run(&ir, SOURCE, &index()), 2, None);
    let ir = IR
        .replace("name: \"rows\"", "name: \"different_module\"")
        .replace(
            "!19 = !DILocation(line: 3, column: 5, scope: !17)",
            "!19 = !DILocation(line: 3, column: 5, scope: !17, inlinedAt: !16)",
        )
        .replace(definition, &definition.replace("!dbg !17", "!dbg !8"));
    let result = run(&ir, SOURCE, &index());
    check(&result, 1, None);
    assert_eq!(result.evidence[0].caller.line, 1);
}

#[test]
fn closure_scope_cannot_borrow_a_site_in_the_outer_function() {
    let source = "pub fn leaf() -> u32 { 7 }\nfn caller() {\n  fn inner() {\n    let c = || 0;\n  }\n  §leaf();\n}";
    // The fixture's reader receives the outer site but the nested function's closure line.
    let base = source.replace('§', "");
    let mut idx = index();
    let caller = idx.documents[0]
        .occurrences
        .iter_mut()
        .find(|o| o.symbol.ends_with("caller()."))
        .unwrap();
    caller.typed_range = None;
    caller.range = vec![1, 3, 9];
    caller.typed_enclosing_range = None;
    caller.enclosing_range = vec![1, 0, 6, 1];
    let call = idx.documents[0]
        .occurrences
        .iter_mut()
        .find(|o| o.symbol.ends_with("leaf().") && o.symbol_roles & 1 == 0)
        .unwrap();
    call.typed_range = None;
    call.range = vec![5, 2, 6];
    let sp = IR.lines().find(|s| s.starts_with("!17 =")).unwrap();
    let ir = IR
        .replace(
            sp,
            &sp.replace("name: \"caller\"", "name: \"{closure#0}\"")
                .replace("line: 2", "line: 4"),
        )
        .replace(
            SITE,
            &SITE.replace("line: 3, column: 5", "line: 6, column: 3"),
        );
    check(&run(&ir, &base, &idx), 0, Some("uncorroborated"));
}

#[test]
fn inner_attributes_and_impl_methods_use_their_written_extent() {
    for (text, allowed) in [
        (
            "pub fn leaf() {}\nimpl T { #![generate] fn caller() {\n §leaf();\n} }",
            false,
        ),
        (
            "pub fn leaf() {}\nimpl Trait for u32 { fn caller() {\n §leaf();\n} }",
            true,
        ),
        (
            "pub fn leaf() {}\nfn outer() {\n fn caller() {\n §leaf();\n} }",
            true,
        ),
    ] {
        check(
            &variant(text, "caller"),
            usize::from(allowed),
            (!allowed).then_some("uncorroborated"),
        );
    }
}

#[test]
fn a_distinct_callee_with_the_same_display_name_on_one_line_is_ambiguous() {
    let mut idx = index();
    let doc = &mut idx.documents[0];
    let mut other = doc
        .occurrences
        .iter()
        .find(|o| o.symbol_roles & 1 != 0 && o.symbol.ends_with("leaf()."))
        .unwrap()
        .clone();
    let mut info = doc
        .symbols
        .iter()
        .find(|s| s.symbol == other.symbol)
        .unwrap()
        .clone();
    info.symbol.push_str("leaf().");
    other.symbol.clone_from(&info.symbol);
    other.typed_range = None;
    other.range = vec![0, 1, 5];
    doc.symbols.push(info);
    doc.occurrences.push(other);
    check(&run(IR, SOURCE, &idx), 0, Some("uncorroborated"));
}

#[test]
fn lookup_uses_descriptor_and_deterministic_kind() {
    use scip::types::symbol_information::Kind;
    let mut idx = index();
    let doc = &mut idx.documents[0];
    for info in &mut doc.symbols {
        "unused display".clone_into(&mut info.display_name);
    }
    let mut duplicate = doc
        .symbols
        .iter()
        .find(|s| s.symbol.ends_with("caller()."))
        .unwrap()
        .clone();
    duplicate.kind = Kind::Variable.into();
    doc.symbols.push(duplicate);
    check(&run(IR, SOURCE, &idx), 1, None);
    idx.documents[0].symbols.reverse();
    check(&run(IR, SOURCE, &idx), 1, None);
    let call = idx.documents[0]
        .occurrences
        .iter_mut()
        .find(|o| o.symbol_roles & 1 == 0 && o.symbol.ends_with("leaf()."))
        .unwrap();
    call.symbol = call.symbol.replace("leaf().", "caller().");
    check(&run(IR, SOURCE, &idx), 0, Some("uncorroborated"));
}

#[test]
fn written_checks_apply_to_the_callee_and_the_closure_scope() {
    for (text, scope) in [
        (
            "#[generated]\nfn leaf(){}\nfn caller(){\n §leaf();\n}",
            "caller",
        ),
        (
            "#![generated]\nfn leaf(){}\nfn caller(){\n §leaf();\n}",
            "caller",
        ),
    ] {
        check(&variant(text, scope), 0, Some("uncorroborated"));
    }
    for source in [
        "pub fn leaf(){}\nfn caller(){\n  macro_rules! saved { () => {} }\n  §leaf();\n}",
        "pub fn leaf(){}\nfn caller(){\n  #[derive(Clone)] struct T;\n  §leaf();\n}",
    ] {
        let (ir, text, idx) = variant_inputs(source, "{closure#0}");
        check(&run(&ir, &text, &idx), 1, None);
        let sub = ir.lines().find(|s| s.starts_with("!17 =")).unwrap();
        check(
            &run(
                &ir.replace(sub, &sub.replace("line: 4", "line: 3")),
                &text,
                &idx,
            ),
            0,
            Some("uncorroborated"),
        );
    }
    let sp = IR.lines().find(|s| s.starts_with("!17 =")).unwrap();
    for bad in [
        sp.replace("line: 2", "line: 1"),
        sp.replace("name: \"caller\"", "name: \"leaf\""),
    ] {
        check(
            &run(&IR.replace(sp, &bad), SOURCE, &index()),
            0,
            Some("uncorroborated"),
        );
    }
}

#[test]
fn an_inlined_location_must_name_the_written_callers_scope_file() {
    let caller = IR.lines().find(|s| s.starts_with("!17 =")).unwrap();
    let module = IR
        .replace(caller, &caller.replace("file: !9", "file: !23"))
        .replace(SITE, &SITE.replace("scope: !17", "scope: !24"))
        + "\n!23 = !DIFile(filename: \"other.rs\", directory: \"@ROOT@\")\n!24 = !DILexicalBlockFile(scope: !17, file: !9, discriminator: 0)\n";
    check(&run(&module, SOURCE, &index()), 0, Some("uncorroborated"));
}

#[test]
fn generic_callee_instances_resolve_to_one_written_method() {
    let (ir, source, idx) = variant_inputs(
        "struct T; impl T { fn leaf<U>() {} }\nfn caller() {\n T::§leaf::<u8>();\n}",
        "caller",
    );
    let sp = ir.lines().find(|s| s.starts_with("!8 =")).unwrap();
    for ty in ["u8", "char"] {
        let module = ir.replace(
            sp,
            &sp.replace("name: \"leaf\"", &format!("name: \"leaf<{ty}>\"")),
        );
        let result = run(&module, &source, &idx);
        check(&result, 1, None);
        assert_eq!(result.evidence[0].callee.col, Some(22));
    }
}

fn attribute_case(source: &str, kept: bool) {
    let rows = variant(source, "caller");
    check(
        &rows,
        usize::from(kept),
        (!kept).then_some("uncorroborated"),
    );
    if kept {
        let row = &rows.evidence[0];
        let point = |before: &str, after: usize| {
            let prefix = &source[..source.find(before).unwrap() + after];
            let line = u32::try_from(prefix.matches('\n').count()).unwrap();
            let column = u32::try_from(prefix.rsplit('\n').next().unwrap().len()).unwrap();
            (FILE, line, Some(column))
        };
        for (anchor, expected) in [
            (&row.caller, point("fn caller", 3)),
            (&row.callee, point("fn leaf", 3)),
        ] {
            assert_eq!(
                (anchor.file.as_str(), anchor.line, anchor.col),
                expected,
                "{source}"
            );
        }
        let site = row.site.as_ref().unwrap();
        assert_eq!(
            (site.file.as_str(), site.line, site.col),
            point("§", 0),
            "{source}"
        );
    }
}

#[test]
fn only_allowed_inner_attributes_keep_calls() {
    for (attr, kept) in [
        ("no_std", true),
        ("no_main", true),
        ("no_implicit_prelude", true),
        ("recursion_limit = \"8\"", true),
        ("type_length_limit = \"16\"", true),
        ("crate_name = \"rows\"", true),
        ("crate_type = \"lib\"", true),
        ("windows_subsystem = \"windows\"", true),
        ("feature(doc_cfg)", true),
        ("feature(doc_notable_trait, doc_auto_cfg)", true),
        ("cfg_attr(docsrs_regex, feature(doc_cfg))", true),
        (
            "cfg_attr(any(), cfg_attr(any(), no_std), recursion_limit = \"8\")",
            true,
        ),
        ("cfg_attr(true, no_std)", true),
        ("r#no_std", true),
        ("r#cfg_attr(true, r#no_std)", true),
        ("feature(r#doc_cfg)", true),
        ("my_attr", false),
        ("r#my_attr", false),
        ("tool::attr", false),
        ("feature(try_trait_v2)", false),
        ("feature(doc_cfg, try_trait_v2)", false),
        ("cfg_attr(any(), my_attr)", false),
        ("cfg_attr(any(), no_std, my_attr)", false),
        ("cfg_attr(false, my_attr)", false),
        ("no_builtins", false),
    ] {
        let source = format!(
            "#![{attr}]\npub fn leaf() {{}}\npub fn caller() {{\n    §leaf();\n    leaf();\n}}"
        );
        attribute_case(&source, kept);
        attribute_case(
            &source.replace("§leaf();\n    leaf();", "leaf();\n    §leaf();"),
            kept,
        );
    }
    attribute_case(
        "pub fn leaf() {}\n#[no_std]\npub fn caller() {\n    §leaf();\n}",
        false,
    );
    attribute_case(
        "#!/usr/bin/env rust-script\n#![no_std]\npub fn leaf() {}\npub fn caller() {\n    §leaf();\n}",
        true,
    );
}

#[test]
fn nested_attribute_owners_keep_unrelated_sites() {
    for (node, kept, control) in [
        ("#[my_attr] let x = §leaf();", false, true),
        ("#[my_attr] §leaf();", false, true),
        (
            "match 0 {\n        #[my_attr] 0 => §leaf(),\n        _ => (),\n    };",
            false,
            true,
        ),
        ("let f = #[my_attr] || §leaf();", false, true),
        ("become §leaf();", false, true),
        ("#[allow(unused)] let x = §leaf();", true, true),
        ("#![my_attr]\n    §leaf();", false, false),
        (
            "{\n        #![my_attr]\n        §leaf();\n    }",
            false,
            true,
        ),
        (
            "match §leaf() {\n        #![my_attr]\n        _ => (),\n    };",
            false,
            true,
        ),
        (
            "let _ = |#[cfg_attr(false, my_attr)]\n        box x| ();\n    §leaf();",
            false,
            false,
        ),
        ("{ #![cfg_attr(false, my_attr)] }\n    §leaf();", true, true),
        ("m!(§leaf());", true, true),
        ("m!(#[my_attr] §leaf());", true, true),
    ] {
        let source = format!("pub fn leaf() {{}}\npub fn caller() {{\n    {node}\n    leaf();\n}}");
        attribute_case(&source, kept);
        attribute_case(
            &source
                .replacen('§', "", 1)
                .replace("\n    leaf();\n}", "\n    §leaf();\n}"),
            control,
        );
    }
    for source in [
        "pub fn leaf() {}\nmod m {\n    #![my_attr]\n    fn caller() {\n        §leaf();\n    }\n}",
        "pub fn leaf() {}\nimpl T {\n    #![my_attr]\n    fn caller() {\n        §leaf();\n    }\n}",
        "pub fn leaf() {\n    #![my_attr]\n}\npub fn caller() {\n    §leaf();\n}",
    ] {
        attribute_case(source, false);
    }
    attribute_case(
        "pub fn leaf() {}\nfn blocked() {\n    let _ = |#[cfg_attr(false, my_attr)]\n        box x| ();\n}\npub fn caller() {\n    §leaf();\n}",
        true,
    );
}
