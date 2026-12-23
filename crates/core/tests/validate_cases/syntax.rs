use crate::fixture::{appended, check, golden, with};

#[test]
fn only_a_call_node_may_name_a_callee_and_it_may_leave_it_out() {
    let row = |outline: &str| {
        let files = appended(
            golden(),
            "syntax.jsonl",
            &[&format!(
                r#"{{"key":"cargo:demo:lib/views/render().","outline":[{outline}],"src":"adapter:x/syntax"}}"#
            )],
        );
        with(files, "manifest.json", |t| {
            t.replace(r#""syntax":0"#, r#""syntax":1"#)
        })
    };
    let without_name = row(
        r#"{"k":"call","range":[6,8,6,38],"children":[{"k":"call","range":[6,8,6,26],"callee":[6,16,6,19]}]}"#,
    );
    assert_eq!(check(&without_name), []);
    let found = check(&row(
        r#"{"k":"branch","range":[3,4,7,5],"callee":[3,7,3,12]}"#,
    ));
    assert!(found.contains(&("syntax.jsonl", "schema")), "{found:?}");
    let found = check(&row(r#"{"k":"call","range":[6,8,6,38],"name":[6,8,6,12]}"#));
    assert!(found.contains(&("syntax.jsonl", "schema")), "{found:?}");
    let outside = row(r#"{"k":"closure","range":[6,8,6,38],"name":[0,0,0,1]}"#);
    assert_eq!(check(&outside), [("syntax.jsonl", "invalid-closure-name")]);
}

#[test]
fn a_local_target_must_name_one_closure_in_its_outline() {
    let row = |outline: &str| {
        let files = appended(
            golden(),
            "syntax.jsonl",
            &[&format!(
                r#"{{"key":"cargo:demo:lib/views/render().","outline":[{outline}],"src":"adapter:x/syntax"}}"#
            )],
        );
        with(files, "manifest.json", |t| {
            t.replace(r#""syntax":0"#, r#""syntax":1"#)
        })
    };
    let named = r#"{"k":"closure","range":[6,16,6,20],"name":[6,12,6,15]}"#;
    let call = r#"{"k":"call","range":[6,22,6,30],"callee":[6,22,6,25],"target":[6,12,6,15]}"#;
    assert_eq!(check(&row(&format!("{named},{call}"))), []);
    assert_eq!(
        check(&row(call)),
        [("syntax.jsonl", "invalid-local-call-target")]
    );
    assert_eq!(
        check(&row(&format!("{named},{named},{call}"))),
        [("syntax.jsonl", "invalid-local-call-target")]
    );
    assert!(
        check(&row(&format!(
            "{named},{}",
            call.replacen("\"call\"", "\"loop\"", 1)
        )))
        .contains(&("syntax.jsonl", "schema"))
    );

    let jsx = r#"{"k":"jsx","range":[6,22,6,30],"tag":[6,23,6,26],"target":[6,12,6,15]}"#;
    assert_eq!(check(&row(&format!("{named},{jsx}"))), []);
    let invalid = [("syntax.jsonl", "invalid-local-jsx-target")];
    assert_eq!(check(&row(jsx)), invalid);
    assert_eq!(check(&row(&format!("{named},{named},{jsx}"))), invalid);
    for bad_tag in ["[6,23,6,23]", "[6,23,7,1]", "[6,21,6,26]", "[6,28,6,31]"] {
        let bad = jsx.replace("[6,23,6,26]", bad_tag);
        assert_eq!(check(&row(&format!("{named},{bad}"))), invalid);
    }
}

#[test]
fn a_syntax_row_must_describe_an_entity() {
    let row = |key: &str| {
        let files = appended(
            golden(),
            "syntax.jsonl",
            &[&format!(r#"{{"key":"{key}","src":"adapter:x/syntax"}}"#)],
        );
        with(files, "manifest.json", |t| {
            t.replace(r#""syntax":0"#, r#""syntax":1"#)
        })
    };
    assert_eq!(check(&row("cargo:demo:lib/views/render().")), []);
    assert_eq!(
        check(&row("cargo:demo:nowhere/")),
        [("syntax.jsonl", "dangling-key")]
    );
}

// Entity variants.

#[test]
fn outline_directives_are_valid_only_on_closures() {
    let row = |node: &str| {
        let files = appended(
            golden(),
            "syntax.jsonl",
            &[&format!(
                r#"{{"key":"cargo:demo:lib/views/render().","outline":[{{"k":"exit","range":[6,4,6,40],"children":[{node}]}}],"src":"adapter:x/syntax"}}"#
            )],
        );
        with(files, "manifest.json", |t| {
            t.replace(r#""syntax":0"#, r#""syntax":1"#)
        })
    };
    assert_eq!(
        check(&row(
            r#"{"k":"closure","range":[6,8,6,38],"directives":["use server"]}"#
        )),
        []
    );
    assert!(
        check(&row(
            r#"{"k":"call","range":[6,8,6,38],"directives":["use server"]}"#
        ))
        .iter()
        .any(|(_, code)| ["schema", "invalid-closure-directives"].contains(code))
    );
}
