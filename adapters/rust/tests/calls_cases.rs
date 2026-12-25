//! Corroboration on a pinned compiler's two-function module and SCIP index.

#[path = "calls_cases/call_admission.rs"]
mod call_admission;

#[path = "calls_cases/instruction_sites.rs"]
mod instruction_sites;

#[path = "calls_cases/written_owners.rs"]
mod written_owners;

use gosanja_adapter_rust::calls::{
    debug::{File, Module, RootFiles},
    rows::{Rows, rows},
};
use gosanja_adapter_rust::ownership::Ownership;
use gosanja_schema::contract::plain_path;
use md5::{Digest, Md5};
use protobuf::Message;
use scip::types::Index;
use serde_json::json;
use std::{collections::BTreeSet, fs, path::Path};
use tempfile::tempdir;

const IR: &str = include_str!("../../../fixtures/ir/rows/rows.ll");
const SOURCE: &str = include_str!("../../../fixtures/ir/rows/src/lib.rs");
const INDEX: &[u8] = include_bytes!("../../../fixtures/ir/rows/index.scip");
const FILE: &str = "src/lib.rs";
const CALL: &str = "  %_0 = call i32 @_RNvCsjCVZgSmFKGc_4rows4leaf(), !dbg !19";
const SITE: &str = "!19 = !DILocation(line: 3, column: 5, scope: !17)";

fn checksum(bytes: &[u8]) -> String {
    use std::fmt::Write;
    Md5::digest(bytes)
        .iter()
        .fold(String::new(), |mut hex, byte| {
            write!(hex, "{byte:02x}").unwrap();
            hex
        })
}
/// `path` as LLVM writes it between quotes, where a backslash is doubled.
fn in_ir(path: &Path) -> String {
    path.to_str().unwrap().replace('\\', r"\\")
}
fn index() -> Index {
    Index::parse_from_bytes(INDEX).unwrap()
}
fn run(ir: &str, source: &str, index: &Index) -> Rows {
    run_units(&[ir], source, index)
}
fn run_units(irs: &[&str], source: &str, index: &Index) -> Rows {
    let dir = tempdir().unwrap();
    let root = plain_path(dir.path().canonicalize().unwrap());
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join(FILE), source).unwrap();
    let modules: Vec<_> = irs
        .iter()
        .map(|ir| {
            let ir = ir.replace("@ROOT@", &in_ir(&root)).replace(
                "34cb2f2a1489a93bacc40e216e394fb0",
                &checksum(source.as_bytes()),
            );
            Module::read(&ir).unwrap()
        })
        .collect();
    let units: Vec<_> = modules.iter().map(|module| (module, "build")).collect();
    rows(
        &units,
        index,
        &mut RootFiles::new(&root),
        &BTreeSet::from(["rows".into()]),
    )
}
fn check(result: &Rows, count: usize, code: Option<&str>) {
    assert_eq!(result.evidence.len(), count, "{result:?}");
    let actual: Vec<_> = result
        .skipped
        .iter()
        .map(|s| (s.file.as_str(), s.code.as_str()))
        .collect();
    assert_eq!(
        actual,
        code.map(|c| (FILE, c)).into_iter().collect::<Vec<_>>()
    );
}
// Move the three real SCIP occurrences to the corresponding tokens in a source variant.
// A marker before the call token allows the IR column to vary separately from its index range.
fn variant(source: &str, scope: &str) -> Rows {
    let (ir, source, idx) = variant_inputs(source, scope);
    run(&ir, &source, &idx)
}
fn variant_inputs(source: &str, scope: &str) -> (String, String, Index) {
    let marked = source.find('§').unwrap();
    let source = source.replace('§', "");
    let point = |offset: usize| {
        let prefix = &source[..offset];
        (
            i32::try_from(prefix.bytes().filter(|b| *b == b'\n').count()).unwrap(),
            i32::try_from(prefix.rsplit('\n').next().unwrap().len()).unwrap(),
        )
    };
    let (line, column) = point(marked);
    let mut ir = IR.replace(
        SITE,
        &format!(
            "!19 = !DILocation(line: {}, column: {}, scope: !17)",
            line + 1,
            column + 1
        ),
    );
    let mut idx = index();
    let doc = &mut idx.documents[0];
    doc.occurrences.retain(|o| o.symbol.ends_with("()."));
    for occ in &mut doc.occurrences {
        let is_def = occ.symbol_roles & 1 != 0;
        let caller = occ.symbol.ends_with("caller().");
        let name = if caller { "caller" } else { "leaf" };
        let offset = if is_def {
            source.find(&format!("fn {name}")).unwrap() + 3
        } else {
            source[marked..].find("leaf").map_or(marked, |n| marked + n)
        };
        let (l, c) = point(offset);
        let width = if source[offset..].starts_with(name) {
            i32::try_from(name.len()).unwrap()
        } else {
            1
        };
        occ.typed_range = None;
        occ.typed_enclosing_range = None;
        occ.range = vec![l, c, c + width];
        occ.enclosing_range.clear();
        if is_def {
            let (el, ec) = if caller {
                point(source.trim_end().len())
            } else {
                point(source[offset..].find('}').unwrap() + offset + 1)
            };
            occ.enclosing_range = vec![l, 0, el, ec];
            let id = if caller { "!17 = " } else { "!8 = " };
            let record = ir
                .lines()
                .find(|line| line.starts_with(id))
                .unwrap()
                .to_owned();
            let original = if caller { 2 } else { 1 };
            let at = if caller && scope.starts_with('{') {
                line + 1
            } else {
                l + 1
            };
            let mut new = record.replace(&format!("line: {original},"), &format!("line: {at},"));
            if caller {
                new = new.replace("name: \"caller\"", &format!("name: \"{scope}\""));
            }
            ir = ir.replace(&record, &new);
        }
    }
    (ir, source, idx)
}
