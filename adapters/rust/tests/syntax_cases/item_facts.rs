use super::*;

#[test]
fn token_sites_follow_use_trees_and_direct_impl_members() {
    let text = concat!(
        "pub use crate::outer::{self, first as named, second as _, nested::*};\n",
        "mod inner { use super::Trait; }\n",
        "fn local() { use crate::other; }\n",
        "opaque! { use crate::hidden; impl Hidden { fn hidden() {} } }\n",
        "impl crate::Generic<u8> { fn method() { fn nested() {} } const VALUE: u8 = 0; }\n",
        "impl path::Trait for Generic<u8> { type Item = u8; }\n",
        "impl Trait for &Generic<u8> { fn borrowed() {} }\n",
        "impl !Trait for Generic<u8> { fn negative() {} }\n",
        "impl Generic<u8> {}\n",
        "impl Trait for <Generic<u8> as Path>::Assoc { fn qualified() {} }\n",
    );
    let dir = tempfile::tempdir().unwrap();
    let root = plain_path(dir.path().canonicalize().unwrap());
    std::fs::write(root.join("lib.rs"), text).unwrap();
    let index = index_of(vec![document("lib.rs", vec![])]);
    syntax::publish(syntax::layer(&root, &index), &root).unwrap();
    let output = std::fs::read_to_string(root.join("syntax.jsonl")).unwrap();
    let rows: Vec<Value> = output
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .filter(|row: &Value| matches!(row["row"].as_str(), Some("impl" | "imports")))
        .collect();
    let token = |line: usize, name: &str| {
        let col = text.lines().nth(line).unwrap().find(name).unwrap();
        json!([line, col, line, col + name.len()])
    };
    let extent = |line: usize| json!([line, 0, line, text.lines().nth(line).unwrap().len()]);
    assert_eq!(
        rows,
        vec![
            json!({"row":"imports","file":"lib.rs","sites":[
                token(0,"crate"), token(0,"outer"), token(0,"self"), token(0,"first"),
                token(0,"named"), token(0,"second"), token(0,"nested"),
                token(1,"super"), token(1,"Trait"), token(2,"crate"), token(2,"other")
            ]}),
            json!({"row":"impl","file":"lib.rs","extent":extent(4),"members":[
                token(4,"method"),token(4,"VALUE")
            ],"self_type":token(4,"Generic")}),
            json!({"row":"impl","file":"lib.rs","extent":extent(5),"members":[
                token(5,"Item")
            ],"self_type":token(5,"Generic"),"trait_type":token(5,"Trait")}),
            json!({"row":"impl","file":"lib.rs","extent":extent(6),"members":[
                token(6,"borrowed")
            ],"trait_type":token(6,"Trait")}),
            json!({"row":"impl","file":"lib.rs","extent":extent(9),"members":[
                token(9,"qualified")
            ],"trait_type":token(9,"Trait")}),
        ]
    );
}

// Items.

#[test]
fn every_item_kind_has_one_row_at_its_name_and_rows_come_in_order() {
    let layer = flow_layer();
    let anchors: Vec<_> = layer
        .rows
        .iter()
        .map(|r| {
            (
                r.anchor.file.as_str(),
                r.anchor.line,
                r.anchor.col.expect("a column"),
            )
        })
        .collect();
    // The file modules at 0:0, then every item in source order; no row for the impl blocks
    // (A9, K19, K23), `mod extra;` (A3), the variants, the fields, or `foreign_item` in the
    // extern block (K43).
    let src = "kit/src/function_items.rs";
    let expected = [
        (APP, 0, 0),   // file module
        (APP, 5, 13),  // marker, macro_rules
        (APP, 8, 7),   // Shell, struct
        (APP, 13, 6),  // INNER_VALUE, constant
        (APP, 14, 3),  // outer, function
        (APP, 16, 9),  // flow, async function
        (APP, 17, 7),  // nested, function in a body
        (APP, 18, 17), // item, macro_rules in a body
        (APP, 41, 3),  // main
        (src, 0, 7),   // narrow
        (src, 1, 10),  // LIMIT in narrow
        (src, 2, 7),   // adjust in narrow
        (src, 9, 7),   // wide
        (src, 10, 10), // LIMIT in wide
        (src, 11, 7),  // adjust in wide
        (src, 17, 11), // Small
        (src, 18, 11), // Large
        (src, 21, 11), // Small::size
        (src, 22, 14), // SIZE in Small::size
        (src, 28, 11), // Large::size
        (src, 29, 14), // SIZE in Large::size
        (src, 35, 4),  // tests
        (src, 39, 7),  // narrow_limit
        (src, 40, 14), // EXPECTED in narrow_limit
        (src, 45, 7),  // wide_limit
        (src, 46, 14), // EXPECTED in wide_limit
        (KIT, 0, 0),   // file module
        (KIT, 2, 13),  // slot, macro_rules
        (KIT, 5, 11),  // Op, struct
        (KIT, 6, 9),   // Flag, enum
        (KIT, 7, 10),  // Bits, union
        (KIT, 8, 9),   // Count, type alias
        (KIT, 9, 10),  // LIMIT, constant
        (KIT, 10, 15), // TOTAL, static
        (KIT, 12, 10), // Adjust, trait
        (KIT, 13, 9),  // Output, associated type
        (KIT, 14, 10), // START, associated constant
        (KIT, 15, 7),  // required, trait method
        (KIT, 20, 11), // apply, method
        (KIT, 24, 9),  // Output in the impl
        (KIT, 25, 10), // START in the impl
        (KIT, 26, 7),  // required in the impl
        (KIT, 33, 7),  // step
        (KIT, 34, 7),  // make
        (KIT, 35, 20), // r#type, raw identifier: the column of `r#`
        (KIT, 36, 18), // foreign_abi
        (KIT, 38, 8),  // a, inline module
        (KIT, 39, 24), // restricted
        (KIT, 40, 18), // shared
        (KIT, 46, 3),  // inactive, under #[cfg(any())]
        (KIT, 48, 13), // one, macro_rules
        (KIT, 50, 13), // int, macro_rules
        (KIT, 52, 7),  // ping
        (KIT, 56, 3),  // pong
    ];
    assert_eq!(anchors, expected);
    assert!(
        layer
            .rows
            .iter()
            .all(|r| r.anchor.name.is_none() && r.body.is_none())
    );
}

#[test]
fn visibility_is_taken_as_written() {
    let layer = flow_layer();
    let visibility = |file, line, col| at(&layer.rows, file, line, col).visibility.as_deref();
    assert_eq!(visibility(KIT, 39, 24), Some("pub(in crate::a)"));
    assert_eq!(visibility(KIT, 40, 18), Some("pub(crate)"));
    assert_eq!(visibility(KIT, 33, 7), Some("pub"));
    assert_eq!(visibility(APP, 14, 3), None);
    assert_eq!(
        only_row("pub( in  crate ) fn f() {}").visibility.as_deref(),
        Some("pub( in  crate )")
    );
}

#[test]
fn qualifiers_are_the_keywords_before_the_item_keyword() {
    let layer = flow_layer();
    let qualifiers = |file, line, col| at(&layer.rows, file, line, col).qualifiers.clone();
    let strings = |q: &[&str]| Some(q.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
    assert_eq!(qualifiers(KIT, 35, 20), strings(&["const", "unsafe"]));
    assert_eq!(qualifiers(APP, 16, 9), strings(&["async"]));
    assert_eq!(qualifiers(KIT, 36, 18), strings(&[r#"extern "C""#]));
    assert_eq!(qualifiers(KIT, 10, 15), strings(&["mut"]));
    assert_eq!(qualifiers(KIT, 33, 7), None);
    // What the fixture does not hold.
    let table: [(&str, &[&str]); 7] = [
        ("extern fn f() {}", &["extern"]),
        ("extern  \"C\"  fn f() {}", &[r#"extern "C""#]),
        ("extern r\"C\" fn f() {}", &[r#"extern r"C""#]),
        (
            "pub const async unsafe extern \"C\" fn f() {}",
            &["const", "async", "unsafe", r#"extern "C""#],
        ),
        ("auto trait T {}", &["auto"]),
        ("unsafe trait T {}", &["unsafe"]),
        ("unsafe auto trait T {}", &["unsafe", "auto"]),
    ];
    for (source, expected) in table {
        assert_eq!(only_row(source).qualifiers, strings(expected), "{source}");
    }
    let rows = syntax::rows(
        "a.rs",
        "impl T for S { default fn f() {} default const C: u8 = 0; default type A = u8; }",
    )
    .expect("parses");
    let qualifiers: Vec<_> = rows.iter().map(|r| r.qualifiers.clone()).collect();
    assert_eq!(
        qualifiers,
        [
            strings(&["default"]),
            strings(&["default"]),
            strings(&["default"])
        ]
    );
}

#[test]
fn attributes_are_the_outer_ones_as_written_without_docs() {
    let layer = flow_layer();
    let attributes = |file, line, col| at(&layer.rows, file, line, col).attributes.clone();
    assert_eq!(
        attributes(KIT, 33, 7),
        Some(vec![
            "#[inline]".to_owned(),
            r#"#[must_use = "use the next count"]"#.to_owned()
        ])
    );
    assert_eq!(
        attributes(KIT, 46, 3),
        Some(vec!["#[cfg(any())]".to_owned()])
    );
    assert_eq!(
        attributes(KIT, 48, 13),
        Some(vec!["#[macro_export]".to_owned()])
    );
    assert_eq!(attributes(APP, 14, 3), None);
    let row = only_row(
        "/** block */\n#[ inline ]\n/// line\n#[doc(hidden)]\nfn f() { #![allow(unused)] }",
    );
    assert_eq!(row.attributes, Some(vec!["#[ inline ]".to_owned()]));
}

#[test]
fn constructs_without_a_row_give_none() {
    for source in [
        "impl S {}",
        "mod m;",
        "use std::fmt;",
        "extern crate core;",
        "extern \"C\" { fn x(); static Y: u8; }",
        "const _: () = ();",
    ] {
        assert_eq!(
            syntax::rows("a.rs", source).expect("parses"),
            [],
            "{source}"
        );
    }
    let rows = syntax::rows("a.rs", "enum E { A, B(u8) } struct S { f: u8 }").expect("parses");
    let names: Vec<_> = rows.iter().map(|r| r.anchor.col).collect();
    assert_eq!(names, [Some(5), Some(27)]);
}
