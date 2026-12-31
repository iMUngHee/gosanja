use std::collections::BTreeMap;

use gosanja_schema::contract::{
    AdapterManifest, AdapterResult, CallEvidence, CallSite, Diagnostic, LayerName, LayerResult,
    LayerStatus, Requirement, Selectable, SkippedFile, SyntaxFact,
};
use gosanja_schema::position::{PositionEncoding, Range, Site};
use gosanja_schema::snapshot::{Context, Mechanism, Resolution, Tool};
use serde_json::{Value, json};

use super::support::{Schemas, anchor, build, outline, to_value};

#[test]
fn token_wire_and_relation_forms_pass_their_schemas() {
    use gosanja_schema::contract::SyntaxLine;

    let schemas = Schemas::load();
    let import = json!({"row":"imports","file":"src/lib.rs","sites":[[4,8,4,13]]});
    let render = json!({
        "row":"renders","file":"src/view.tsx","sites":[
            {"range":[4,8,4,13],"symbol":"scip-typescript npm demo 1.0.0 src/`view.tsx`/Panel()."}
        ]
    });
    let impl_row = json!({
        "row":"impl","file":"src/lib.rs","extent":[8,0,10,1],
        "members":[[9,7,9,10]],"self_type":[8,5,8,11]
    });
    for value in [&import, &render, &impl_row] {
        let typed: SyntaxLine = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(&to_value(&typed), value);
        schemas.assert_valid("syntax-fact", value);
        let mut extended = value.clone();
        extended["later_field"] = json!(true);
        schemas.assert_valid("syntax-fact", &extended);
        assert_eq!(
            serde_json::from_value::<SyntaxLine>(extended).unwrap(),
            typed
        );
    }
    for value in [
        json!({"row":"imports","file":"src/lib.rs","sites":[]}),
        json!({"row":"imports","file":"src/lib.rs","sites":[[4,8,4,13],[4,8,4,13]]}),
        json!({"row":"imports","file":"../lib.rs","sites":[[4,8,4,13]]}),
        json!({"row":"renders","file":"src/view.tsx","sites":[]}),
        json!({"row":"renders","file":"src/view.tsx","sites":[[4,8,4,13]]}),
        json!({"row":"renders","file":"src/view.tsx","sites":[{"range":[4,8,4,13]}]}),
        json!({"row":"renders","file":"src/view.tsx","sites":[{"range":[4,8,4,13],"symbol":""}]}),
        json!({"row":"impl","file":"src/lib.rs","extent":[8,0,10,1],"members":[[9,7,9,10]]}),
        json!({"row":"impl","file":"src/lib.rs","extent":[8,0,10,1],"members":[],"self_type":[8,5,8,11]}),
        json!({"row":"unknown","anchor":{"file":"src/lib.rs","line":0,"col":0}}),
    ] {
        schemas.assert_invalid("syntax-fact", &value);
    }

    let site = json!(["src/lib.rs", 4, 8, 4, 13]);
    let from = "cargo:demo:views/render().";
    let to = "cargo:demo:views/empty().";
    let reference = json!({
        "from":from,"to":to,"rel":"ref","roles":["import"],"sites":[site],
        "syntax_import_sites":[site],"src":"core:reference-in-body"
    });
    schemas.assert_valid("relation", &reference);
    let mut rendered = json!({
        "from":from,"to":to,"rel":"ref","roles":["read","render"],"sites":[site],
        "src":"core:reference-in-body"
    });
    schemas.assert_valid("relation", &rendered);
    rendered["sites"] = json!([]);
    schemas.assert_invalid("relation", &rendered);
    rendered["sites"] = json!([site]);
    rendered["src"] = json!("adapter:typescript/syntax");
    schemas.assert_invalid("relation", &rendered);
    for (field, invalid) in [
        ("roles", json!(["read"])),
        ("syntax_import_sites", json!([])),
    ] {
        let mut row = reference.clone();
        row[field] = invalid;
        schemas.assert_invalid("relation", &row);
    }
    for kind in ["impl-self-type", "impl-trait"] {
        let mut row =
            json!({"from":from,"to":to,"rel":kind,"sites":[site],"src":"adapter:rust/syntax"});
        schemas.assert_valid("relation", &row);
        row["sites"] = json!([]);
        schemas.assert_invalid("relation", &row);
        let mut diff = json!({
            "change":"added","from":{"old":from,"new":from},"to":{"old":to,"new":to},"rel":kind
        });
        let typed: gosanja_schema::diff::RelationRow =
            serde_json::from_value(diff.clone()).unwrap();
        assert_eq!(to_value(&typed), diff);
        schemas.assert_valid("diff-relation", &diff);
        diff["roles"] = json!([]);
        schemas.assert_invalid("diff-relation", &diff);
    }
    let mut gap = json!({
        "gap":"ambiguous-impl","file":"src/lib.rs","range":[8,0,10,1],
        "layer":"syntax","src":"adapter:rust/syntax"
    });
    schemas.assert_valid("gap", &gap);
    gap["count"] = json!(1);
    schemas.assert_invalid("gap", &gap);
    schemas.assert_valid("gap", &json!({
        "gap":"unknown-file","file":"src/omitted.rs","layer":"syntax","src":"adapter:rust/syntax"
    }));
}

#[test]
fn every_adapter_file_type_passes_its_schema() {
    let schemas = Schemas::load();

    let manifest = AdapterManifest {
        contract: "0.3".into(),
        name: "fake".into(),
        version: "0.0.1".into(),
        languages: vec!["rust".into()],
        position_encoding: PositionEncoding::Utf16,
        layers: vec![LayerName::Base, LayerName::Syntax, LayerName::Calls],
        requires: Some(vec![Requirement {
            tool: "rust-analyzer".into(),
            version: None,
        }]),
        markers: Some(vec!["Cargo.toml".into()]),
        selects: Some(vec![Selectable::Target, Selectable::Features]),
    };
    schemas.assert_valid("adapter-manifest", &to_value(&manifest));

    let result = AdapterResult {
        contract: "0.3".into(),
        layers: BTreeMap::from([
            (
                "base".to_owned(),
                LayerResult {
                    status: LayerStatus::Ok,
                    diagnostics: None,
                    skipped: Some(vec![SkippedFile {
                        file: "src/generated.rs".into(),
                        code: "parse-error".into(),
                    }]),
                    merged: None,
                },
            ),
            (
                "syntax".to_owned(),
                LayerResult {
                    status: LayerStatus::Failed,
                    diagnostics: Some(vec![Diagnostic {
                        code: "parse-error".into(),
                        message: Some("src/a.rs: pid 4242 after 31 ms".into()),
                    }]),
                    skipped: None,
                    merged: None,
                },
            ),
        ]),
        context: Some(Context {
            target: "linux-amd64".into(),
            features: vec!["debug".into()],
        }),
        builds: Some(vec![build("debug-default")]),
        tools: Some(vec![Tool {
            name: "rust-analyzer".into(),
            version: "1.99.1".into(),
        }]),
        inactive: None,
        unresolved_modules: Some(vec![Site::new("src/generated.rs", Range::new(1, 8, 1, 12))]),
    };
    schemas.assert_valid("adapter-result", &to_value(&result));
    schemas.assert_valid("adapter-result", &json!({"contract": "0.3", "layers": {}}));

    let fact = SyntaxFact {
        anchor: anchor(Some(7), None),
        body: Some(Range::new(2, 0, 8, 1)),
        visibility: Some("pub".into()),
        qualifiers: Some(vec![]),
        attributes: Some(vec!["derive:Debug".into()]),
        directives: Some(vec!["use server".into()]),
        outline: Some(outline()),
    };
    schemas.assert_valid("syntax-fact", &to_value(&fact));
    schemas.assert_valid(
        "syntax-fact",
        &to_value(&SyntaxFact {
            anchor: anchor(None, Some("render")),
            body: None,
            visibility: None,
            qualifiers: None,
            attributes: None,
            directives: None,
            outline: None,
        }),
    );

    let evidence = CallEvidence {
        caller: anchor(Some(7), None),
        callee: anchor(None, Some("drop")),
        mechanism: Mechanism::Drop,
        resolution: Resolution::Direct,
        site: Some(CallSite {
            file: "src/views.rs".into(),
            line: 8,
            col: None,
        }),
        build: "debug-default".into(),
    };
    schemas.assert_valid("call-evidence", &to_value(&evidence));
    schemas.assert_valid(
        "call-evidence",
        &to_value(&CallEvidence {
            site: None,
            ..evidence
        }),
    );
}

#[test]
fn markers_are_portable_file_names() {
    let schemas = Schemas::load();
    let manifest = json!({"contract": "0.3", "name": "x", "version": "1", "languages": ["rust"], "position_encoding": "utf-8", "layers": ["base"]});
    schemas.assert_valid("adapter-manifest", &manifest);
    let mut with = manifest.clone();
    with["markers"] = json!(["Cargo.toml", "go.mod", ".tool-versions", "a_b-c.1"]);
    schemas.assert_valid("adapter-manifest", &with);
    with["markers"] = json!([]);
    schemas.assert_valid("adapter-manifest", &with);
    for marker in [
        "", ".", "..", "a/b", "a\\b", "C:x", "a\u{0}b", "a b", "a\nb",
    ] {
        let mut bad = manifest.clone();
        bad["markers"] = json!([marker]);
        schemas.assert_invalid("adapter-manifest", &bad);
    }
}

#[test]
fn every_layer_may_list_skipped_files() {
    let schemas = Schemas::load();
    let entry = |skipped: Value| json!({"status": "ok", "skipped": skipped});
    for layer in ["base", "syntax", "calls"] {
        let result = |skipped: Value| json!({"contract": "0.3", "layers": {layer: entry(skipped)}});
        schemas.assert_valid("adapter-result", &result(json!([])));
        schemas.assert_valid(
            "adapter-result",
            &result(json!([{"file": "src/a.rs", "code": "parse-error"}, {"file": "b.rs", "code": "too-large", "later": 1}])),
        );
        for bad in [
            json!({"file": "/abs/a.rs", "code": "parse-error"}),
            json!({"file": "C:/a.rs", "code": "parse-error"}),
            json!({"file": "src/../a.rs", "code": "parse-error"}),
            json!({"file": "src/a.rs", "code": "Parse error"}),
            json!({"file": "src/a.rs"}),
            json!({"code": "parse-error"}),
        ] {
            schemas.assert_invalid("adapter-result", &result(json!([bad])));
        }
        // A failed layer's entry is checked too.
        schemas.assert_invalid(
            "adapter-result",
            &json!({"contract": "0.3", "layers": {layer: {"status": "failed", "skipped": [{"file": "/a.rs", "code": "x"}]}}}),
        );
    }
}

#[test]
fn only_a_call_node_names_a_callee_and_it_may_omit_it() {
    let schemas = Schemas::load();
    let row = |node: Value| json!({"key": "cargo:demo:a/f().", "outline": [node], "src": "adapter:x/syntax"});
    let fact =
        |node: Value| json!({"anchor": {"file": "a.rs", "line": 0, "col": 3}, "outline": [node]});
    let call_without = json!({"k": "call", "range": [1, 4, 1, 12], "children": [{"k": "call", "range": [1, 4, 1, 10], "callee": [1, 4, 1, 8]}]});
    let branch_with = json!({"k": "branch", "range": [1, 4, 1, 12], "callee": [1, 4, 1, 8]});
    schemas.assert_valid("syntax", &row(call_without.clone()));
    schemas.assert_valid("syntax-fact", &fact(call_without));
    schemas.assert_invalid("syntax", &row(branch_with.clone()));
    schemas.assert_invalid("syntax-fact", &fact(branch_with));
}

#[test]
fn jsx_requires_a_tag_and_target_and_reserves_the_tag_for_jsx() {
    let schemas = Schemas::load();
    let row = |node: &Value| json!({"key": "cargo:demo:a/f().", "outline": [node], "src": "adapter:x/syntax"});
    let fact =
        |node: &Value| json!({"anchor": {"file": "a.rs", "line": 0, "col": 3}, "outline": [node]});
    let jsx =
        json!({"k": "jsx", "range": [1, 4, 1, 12], "tag": [1, 5, 1, 8], "target": [0, 0, 0, 3]});
    schemas.assert_valid("syntax", &row(&jsx));
    schemas.assert_valid("syntax-fact", &fact(&jsx));
    for field in ["tag", "target"] {
        let mut invalid = jsx.clone();
        invalid.as_object_mut().unwrap().remove(field);
        schemas.assert_invalid("syntax", &row(&invalid));
        schemas.assert_invalid("syntax-fact", &fact(&invalid));
    }
    let mut call = jsx;
    call["k"] = json!("call");
    call["callee"] = json!([1, 5, 1, 8]);
    schemas.assert_invalid("syntax", &row(&call));
    schemas.assert_invalid("syntax-fact", &fact(&call));
}
