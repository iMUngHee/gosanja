#![cfg(unix)]
#[path = "protocol/cli.rs"]
mod cli;
mod support;

#[path = "protocol/base_admission.rs"]
mod base_admission;

#[path = "protocol/call_probe.rs"]
mod call_probe;

#[path = "protocol/published_calls.rs"]
mod published_calls;

use gosanja_core::schemas::{Schema, validator};
use protobuf::Message;
use scip::types::{Document, Index};
use serde_json::{Value, json};
use std::{
    fmt::Write as _,
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    process::Command,
};
use support::{Case, listing};

fn failed(c: &Case, cmd: &mut Command, code: &str, tools: &[&str]) -> Vec<u8> {
    let before = listing(&c.root);
    let o = cmd.output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains(code),
        "{code}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    if code == "index-incomplete" && c.root.join("third/src/lib.rs").exists() {
        assert!(String::from_utf8_lossy(&o.stderr).contains("third/src/lib.rs"));
    }
    let bytes = fs::read(c.out.join("result.json")).unwrap();
    let r: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(validator(Schema::AdapterResult).is_valid(&r), "{r}");
    assert_eq!(
        r["layers"]["base"],
        json!({"status":"failed","diagnostics":[{"code":code}]})
    );
    let names: Vec<_> = r["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, tools);
    assert_eq!(r.get("tools").is_some(), !tools.is_empty());
    assert!(!c.out.join("index.scip").exists());
    assert!(!c.out.join("syntax.jsonl").exists());
    for layer in ["syntax", "calls"] {
        assert_eq!(
            r["layers"][layer],
            json!({"status":"failed","diagnostics":[{"code":"base-failed"}]})
        );
    }
    assert!(r.get("builds").is_none());
    assert!(!c.out.join("calls.jsonl").exists());
    assert_eq!(before, listing(&c.root));
    bytes
}

// The calls layer. A probe package replaces the fixture: a library whose `caller` calls
// `leaf`, with an index written here, so that a row exists when the layer succeeds.

const PROBE_LIB: &str =
    "pub fn leaf() -> u32 {\n    1\n}\n\npub fn caller() -> u32 {\n    leaf()\n}\n";

/// A probe package at the case's root: `Cargo.toml` from `manifest` (a `[package]` named
/// `probe` is written before it), the given files, its lock file and an index of
/// `src/lib.rs` with `leaf`, `caller` and the reference between them.
fn probe(c: &Case, manifest: &str, files: &[(&str, &str)]) {
    fs::remove_dir_all(&c.root).unwrap();
    fs::create_dir_all(c.root.join("src")).unwrap();
    fs::write(
        c.root.join("Cargo.toml"),
        format!("[package]\nname = \"probe\"\nversion = \"0.1.0\"\nedition = \"2024\"\n{manifest}"),
    )
    .unwrap();
    fs::write(c.root.join("src/lib.rs"), PROBE_LIB).unwrap();
    for (path, text) in files {
        let path = c.root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    lock(c);
    write_index(c, &[("src/lib.rs", probe_document())]);
}

fn lock(c: &Case) {
    let o = c
        .command(&c.bin.join("cargo"))
        .current_dir(&c.root)
        .args(["generate-lockfile", "--offline"])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

fn write_index(c: &Case, documents: &[(&str, Vec<scip::types::Occurrence>)]) {
    let mut index = Index::new();
    for (path, occurrences) in documents {
        let mut doc = Document::new();
        doc.relative_path.push_str(path);
        doc.position_encoding =
            scip::types::PositionEncoding::UTF8CodeUnitOffsetFromLineStart.into();
        doc.occurrences.clone_from(occurrences);
        // Every defined symbol is a function, as `rust-analyzer` reports one.
        let defined: std::collections::BTreeSet<&str> = occurrences
            .iter()
            .filter(|o| !o.enclosing_range.is_empty())
            .map(|o| o.symbol.as_str())
            .collect();
        for symbol in defined {
            let mut info = scip::types::SymbolInformation::new();
            info.symbol.push_str(symbol);
            info.kind = scip::types::symbol_information::Kind::Function.into();
            info.display_name.push_str(
                symbol
                    .rsplit(' ')
                    .next()
                    .unwrap()
                    .trim_end_matches("().")
                    .rsplit('/')
                    .next()
                    .unwrap(),
            );
            doc.symbols.push(info);
        }
        index.documents.push(doc);
    }
    fs::write(c.root.join("index.scip"), index.write_to_bytes().unwrap()).unwrap();
}

fn occurrence(
    symbol: &str,
    range: [i32; 3],
    enclosing: Option<[i32; 4]>,
) -> scip::types::Occurrence {
    let mut o = scip::types::Occurrence::new();
    o.symbol.push_str(symbol);
    o.range = range.to_vec();
    if let Some(e) = enclosing {
        o.symbol_roles = scip::types::SymbolRole::Definition as i32;
        o.enclosing_range = e.to_vec();
    }
    o
}

/// `leaf` and `caller` of `PROBE_LIB`, and the reference on `caller`'s body line.
fn probe_document() -> Vec<scip::types::Occurrence> {
    let leaf = "rust-analyzer cargo probe 0.1.0 lib/leaf().";
    let caller = "rust-analyzer cargo probe 0.1.0 lib/caller().";
    vec![
        occurrence(leaf, [0, 7, 11], Some([0, 0, 2, 1])),
        occurrence(caller, [4, 7, 13], Some([4, 0, 6, 1])),
        occurrence(leaf, [5, 4, 8], None),
    ]
}

/// Replaces `name` on the case's `PATH` by a script that runs `body` with `$REAL` the
/// program it replaces. The case's `PATH` holds few programs, so the script calls the
/// host's `cat`, `grep`, `sed` and `rm` by their paths. `edit SCRIPT FILE` runs `sed` on a
/// file in place, which `sed -i` spells differently in GNU and BSD `sed`.
fn wrap(c: &Case, name: &str, body: &str) {
    let real = fs::canonicalize(c.bin.join(name)).unwrap();
    let script = c.bin.join(format!("{name}.wrapper"));
    let mut tools = String::new();
    for tool in ["cat", "grep", "sed", "rm"] {
        let path = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|d| d.join(tool))
            .find(|p| p.is_file())
            .unwrap();
        writeln!(tools, "{tool}() {{ '{}' \"$@\"; }}", path.display()).unwrap();
    }
    tools.push_str(
        "edit() { sed \"$1\" \"$2\" > \"$2.edit\" && cat \"$2.edit\" > \"$2\" && rm \"$2.edit\"; }\n",
    );
    fs::write(
        &script,
        format!("#!/bin/sh\n{tools}REAL='{}'\n{body}\n", real.display()),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    fs::rename(script, c.bin.join(name)).unwrap();
}

/// Runs the adapter and gives `result.json`, after checking it against its schema.
fn calls_run(c: &Case) -> (Value, String) {
    let o = c.index().output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let r: Value = serde_json::from_slice(&fs::read(c.out.join("result.json")).unwrap()).unwrap();
    assert!(validator(Schema::AdapterResult).is_valid(&r), "{r}");
    (r, String::from_utf8_lossy(&o.stderr).into_owned())
}

fn row_files(c: &Case) -> Vec<String> {
    calls_rows(c)
        .iter()
        .map(|r| r["site"]["file"].as_str().unwrap().to_owned())
        .collect()
}

fn calls_rows(c: &Case) -> Vec<Value> {
    fs::read_to_string(c.out.join("calls.jsonl"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

/// A probe with a binary beside the library: the binary is built first, then the library.
fn probe_with_binary(c: &Case) {
    probe(
        c,
        "",
        &[("src/main.rs", "fn main() {\n    probe::caller();\n}\n")],
    );
    write_index(
        c,
        &[("src/lib.rs", probe_document()), ("src/main.rs", vec![])],
    );
}
