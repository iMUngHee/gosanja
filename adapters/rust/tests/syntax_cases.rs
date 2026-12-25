//! The syntax layer, fact by fact, against `fixtures/rust-flow` and against source strings.
//!
//! Every expected value below was derived by hand from the source text, not from the adapter's
//! output: lines are zero-based and columns count characters.

#[path = "syntax_cases/item_facts.rs"]
mod item_facts;

#[path = "syntax_cases/body_outlines.rs"]
mod body_outlines;

#[path = "syntax_cases/source_admission.rs"]
mod source_admission;

use std::path::{Path, PathBuf};

use gosanja_adapter_rust::syntax;
use gosanja_schema::contract::{SyntaxFact, plain_path};
use gosanja_schema::position::Range;
use serde_json::{Value, json};

const APP: &str = "app/src/main.rs";
const KIT: &str = "kit/src/lib.rs";

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/rust-flow")
}

fn index(path: &Path) -> scip::types::Index {
    use protobuf::Message;
    scip::types::Index::parse_from_bytes(&std::fs::read(path).expect("an index"))
        .expect("a SCIP index")
}

fn flow_layer() -> syntax::Layer {
    let root = plain_path(fixture().canonicalize().expect("the fixture"));
    syntax::layer(&root, &index(&root.join("index.scip")))
}

fn at<'a>(rows: &'a [SyntaxFact], file: &str, line: u32, col: u32) -> &'a SyntaxFact {
    rows.iter()
        .find(|r| r.anchor.file == file && r.anchor.line == line && r.anchor.col == Some(col))
        .unwrap_or_else(|| panic!("no row at {file}:{line}:{col}"))
}

fn outline(row: &SyntaxFact) -> Value {
    serde_json::to_value(row.outline.as_ref().expect("an outline")).expect("serialisable")
}

/// One outline node on one line: kind, detail, line, start, end, callee columns, children.
fn node(
    k: &str,
    detail: Option<&str>,
    line: u32,
    start: u32,
    end: u32,
    callee: Option<(u32, u32)>,
    children: Vec<Value>,
) -> Value {
    let mut v = json!({"k": k, "range": [line, start, line, end]});
    if let Some(d) = detail {
        v["detail"] = json!(d);
    }
    if let Some((a, b)) = callee {
        v["callee"] = json!([line, a, line, b]);
    }
    if !children.is_empty() {
        v["children"] = Value::Array(children);
    }
    v
}

fn leaf(k: &str, detail: Option<&str>, line: u32, start: u32, end: u32) -> Value {
    node(k, detail, line, start, end, None, vec![])
}

fn named(mut node: Value, name: [u32; 4]) -> Value {
    node["name"] = json!(name);
    node
}

fn linked(mut node: Value, target: [u32; 4]) -> Value {
    node["target"] = json!(target);
    node
}

fn call(
    line: u32,
    start: u32,
    end: u32,
    callee: Option<(u32, u32)>,
    children: Vec<Value>,
) -> Value {
    node("call", None, line, start, end, callee, children)
}

fn only_row(source: &str) -> SyntaxFact {
    let rows = syntax::rows("a.rs", source).expect("parses");
    assert_eq!(rows.len(), 1, "{rows:?}");
    rows.into_iter().next().expect("one row")
}

fn document(path: &str, occurrences: Vec<scip::types::Occurrence>) -> scip::types::Document {
    scip::types::Document {
        relative_path: path.to_owned(),
        occurrences,
        ..Default::default()
    }
}

fn index_of(documents: Vec<scip::types::Document>) -> scip::types::Index {
    scip::types::Index {
        documents,
        ..Default::default()
    }
}
