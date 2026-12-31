//! The engine finds the adapter and runs it, and the syntax facts of `fixtures/rust-flow`
//! reach the snapshot through the join. Every expected value is derived by hand from the
//! source; every process runs in an environment the test builds, so nothing installed on
//! the host decides a result.
#![cfg(unix)]

#[expect(dead_code, reason = "these runs use part of the shared harness")]
mod support;

#[path = "end_to_end/snapshot_publication.rs"]
mod snapshot_publication;

#[path = "end_to_end/syntax_admission.rs"]
mod syntax_admission;

#[path = "end_to_end/token_sites.rs"]
mod token_sites;

#[path = "end_to_end/call_evidence.rs"]
mod call_evidence;

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use protobuf::Message;
use scip::types::{Document, Index, Occurrence, PositionEncoding, SymbolInformation, SymbolRole};
use serde_json::{Value, json};
use support::{Case, engine, listing};

#[path = "end_to_end/build_targets.rs"]
mod build_targets;
#[path = "end_to_end/check_cache.rs"]
mod check_cache;
#[path = "end_to_end/check_reuse.rs"]
mod check_reuse;
#[path = "end_to_end/stand_in.rs"]
mod stand_in;

const APP: &str = "app/src/main.rs";
const KIT: &str = "kit/src/lib.rs";
const FUNCTION_ITEMS: &str = "kit/src/function_items.rs";

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/rust-flow")
}

fn table(snapshot: &Path, name: &str) -> Vec<Value> {
    fs::read_to_string(snapshot.join(name))
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .lines()
        .map(|l| serde_json::from_str(l).expect("JSON"))
        .collect()
}

#[track_caller]
fn ok(output: &Output) {
    assert!(
        output.status.success(),
        "exit {:?}\n{}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A case whose project is a copy of the fixture named `rust-flow`, as the golden was made,
/// with the adapter installed where the engine looks for it.
fn rust_flow() -> (Case, PathBuf) {
    let case = Case::new();
    let root = case.temp.path().join("rust-flow");
    fs::rename(&case.root, &root).expect("rename the copy");
    symlink(
        support::adapter_binary(),
        case.bin.join("gosanja-adapter-rust"),
    )
    .expect("install the adapter");
    (case, root)
}

/// `gosanja index --root <root> --out <out>`, the adapter chosen by its marker.
fn index_command(case: &Case, root: &Path, out: &Path) -> Command {
    let mut command = case.command(engine());
    command
        .arg("index")
        .arg("--root")
        .arg(root)
        .arg("--out")
        .arg(out);
    command
}

fn index(case: &Case, root: &Path, out: &Path) -> Output {
    index_command(case, root, out)
        .output()
        .expect("gosanja runs")
}

/// A snapshot made on this host as the goldens' `x86_64` Linux host makes it: a build without
/// `--target` takes its target from the host, and the manifest records it.
fn on_golden_host(mut files: Vec<(String, Vec<u8>)>) -> Vec<(String, Vec<u8>)> {
    let host = format!("\"target\":\"{}\"", support::host_ir_triple());
    for (name, bytes) in &mut files {
        if name == "manifest.json" {
            *bytes = String::from_utf8_lossy(bytes)
                .replace(&host, "\"target\":\"x86_64-unknown-linux-gnu\"")
                .into_bytes();
        }
    }
    files
}

/// The test program replays a fixed index without probing Cargo's platform. Everything
/// other than the embedded analyser's target must still match the shipped snapshot.
fn program_golden(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files = snapshot_bytes(dir);
    let (_, bytes) = files
        .iter_mut()
        .find(|(name, _)| name == "manifest.json")
        .expect("manifest");
    let mut manifest: gosanja_schema::snapshot::Manifest =
        serde_json::from_slice(bytes).expect("manifest");
    let context = manifest.scopes[0].context.take().expect("embedded target");
    assert_eq!(context.target, "x86_64-unknown-linux-gnu");
    assert_eq!(context.features, Vec::<String>::new());
    *bytes = serde_json::to_vec(&manifest).expect("manifest");
    bytes.push(b'\n');
    files
}

/// Every file of a snapshot directory, by name.
fn snapshot_bytes(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<_> = fs::read_dir(dir)
        .expect("a snapshot")
        .map(|e| {
            let e = e.expect("an entry");
            (
                e.file_name().to_string_lossy().into_owned(),
                fs::read(e.path()).expect("readable"),
            )
        })
        .collect();
    files.sort();
    files
}

/// A case whose project is a copy of `fixtures/rust-calls`, as its golden was made.
fn rust_calls() -> (Case, PathBuf) {
    let case = Case::new();
    let root = case.temp.path().join("rust-calls");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    support::copy_tree(&fixtures.join("rust-calls"), &root);
    fs::remove_dir_all(root.join("expected")).expect("drop the golden from the copy");
    symlink(
        support::adapter_binary(),
        case.bin.join("gosanja-adapter-rust"),
    )
    .expect("install the adapter");
    (case, root)
}

fn definition(symbol: &str, name: [i32; 3], enclosing: [i32; 3]) -> Occurrence {
    Occurrence {
        symbol: symbol.to_owned(),
        symbol_roles: SymbolRole::Definition as i32,
        range: name.to_vec(),
        enclosing_range: enclosing.to_vec(),
        ..Default::default()
    }
}

fn syntax_state(snapshot: &Path) -> Value {
    let manifest: Value =
        serde_json::from_slice(&fs::read(snapshot.join("manifest.json")).expect("a manifest"))
            .expect("JSON");
    manifest["scopes"][0]["layers"]["syntax"].clone()
}
