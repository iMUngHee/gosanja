//! The installed adapter analyses with the rust-analyzer libraries it is built with. These runs
//! start it on small projects written here, in an environment whose `PATH` holds `cargo`, the
//! compiler and the linker and either no `rust-analyzer` or one that records being run.
#![cfg(unix)]

#[expect(dead_code, reason = "these runs use part of the shared harness")]
mod support;

use protobuf::Message as _;
use scip::types::{Index, SymbolRole};
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::Output;
use support::{Case, shipped_binary};

const TOOL: &str = "0.0.358+gosanja.1";

/// One run of the analyser at a time, across the test programs of a run: each takes about half
/// a gibibyte, and a test runner starts as many tests as the host has threads.
fn analyser_turn() -> fs::File {
    let lock = fs::File::create(Path::new(env!("CARGO_TARGET_TMPDIR")).join("analyser.lock"))
        .expect("the lock file");
    lock.lock().expect("the lock");
    lock
}

/// A case whose project holds `files`, locked.
fn project(files: &[(&str, &str)]) -> Case {
    let case = Case::new();
    fs::remove_dir_all(&case.root).expect("remove the default fixture copy");
    for (path, text) in files {
        let path = case.root.join(path);
        fs::create_dir_all(path.parent().expect("a parent")).expect("mkdir");
        fs::write(path, text).expect("write");
    }
    let locked = case
        .command(&case.bin.join("cargo"))
        .current_dir(&case.root)
        .args(["generate-lockfile", "--offline"])
        .output()
        .expect("cargo runs");
    assert!(
        locked.status.success(),
        "{}",
        String::from_utf8_lossy(&locked.stderr)
    );
    case
}

/// The installed adapter's base layer on the case's project.
fn index(case: &Case) -> Output {
    let _turn = analyser_turn();
    let mut command = case.command(shipped_binary());
    command
        .arg("index")
        .arg("--root")
        .arg(&case.root)
        .arg("--out")
        .arg(&case.out)
        .args(["--layers", "base"]);
    command.output().expect("the adapter runs")
}

fn result(case: &Case) -> Value {
    serde_json::from_slice(&fs::read(case.out.join("result.json")).expect("a result"))
        .expect("JSON")
}

fn published(case: &Case) -> Index {
    Index::parse_from_bytes(&fs::read(case.out.join("index.scip")).expect("an index"))
        .expect("SCIP")
}

fn defines(index: &Index, file: &str, symbol: &str) -> bool {
    index.documents.iter().any(|document| {
        document.relative_path == file
            && document.occurrences.iter().any(|occurrence| {
                occurrence.symbol == symbol
                    && occurrence.symbol_roles == SymbolRole::Definition as i32
            })
    })
}

fn refers(index: &Index, file: &str, symbol: &str) -> bool {
    index.documents.iter().any(|document| {
        document.relative_path == file
            && document
                .occurrences
                .iter()
                .any(|occurrence| occurrence.symbol == symbol && occurrence.symbol_roles == 0)
    })
}

/// One package with nothing to build before it can be analysed.
const NATIVE: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[package]\nname = \"plain\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    ),
    (
        "src/lib.rs",
        "pub fn made() -> String {\n    String::new()\n}\n#[cfg(test)]\nfn in_tests() {}\n#[cfg(miri)]\npub fn under_miri() {}\n",
    ),
    (
        "tests/it.rs",
        "#[test]\nfn uses() {\n    plain::made();\n}\n",
    ),
];

/// A package with a path dependency: Cargo's messages of one check are replayed.
const REPLAY: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[workspace]\nmembers = [\"dep\"]\nresolver = \"3\"\n[package]\nname = \"user\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\ndep = { path = \"dep\" }\n",
    ),
    (
        "src/lib.rs",
        "pub fn made() -> String {\n    dep::given();\n    String::new()\n}\n",
    ),
    (
        "dep/Cargo.toml",
        "[package]\nname = \"dep\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    ),
    ("dep/src/lib.rs", "pub fn given() {}\n"),
];

/// A dependency Cargo builds twice, with other features for the build script: the adapter
/// describes every compiler invocation.
const SPLIT: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[workspace]\nmembers = [\"dep\"]\nresolver = \"3\"\n[package]\nname = \"user\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\ndep = { path = \"dep\", features = [\"normal\"] }\n[build-dependencies]\ndep = { path = \"dep\", features = [\"build\"] }\n",
    ),
    (
        "src/lib.rs",
        "pub fn made() -> String {\n    dep::given();\n    String::new()\n}\n",
    ),
    ("build.rs", "fn main() {\n    dep::given();\n}\n"),
    (
        "dep/Cargo.toml",
        "[package]\nname = \"dep\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[features]\nnormal = []\nbuild = []\n",
    ),
    ("dep/src/lib.rs", "pub fn given() {}\n"),
];

const STRING_NEW: &str = "rust-analyzer cargo alloc https://github.com/rust-lang/rust/library/alloc string/impl#[String]new().";

#[test]
fn every_path_indexes_with_the_analyser_built_in_and_runs_none_of_the_hosts() {
    for (name, files, package) in [
        ("native", NATIVE, "plain"),
        ("replay", REPLAY, "user"),
        ("split", SPLIT, "user"),
    ] {
        for sentinel in [true, false] {
            let case = project(files);
            let record = case.temp.path().join("the-hosts-analyser-ran");
            if sentinel {
                case.stub(&format!("echo \"$@\" >> '{}'", record.display()));
            } else {
                fs::remove_file(case.bin.join("rust-analyzer")).expect("remove the stub");
            }
            let output = index(&case);
            let log = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "{name}: {log}");
            let result = result(&case);
            assert_eq!(result["layers"]["base"]["status"], "ok", "{name}: {log}");
            assert!(!record.exists(), "{name}: the host's rust-analyzer was run");

            // The path the base layer took, as its request to the child records it.
            let request: Value = serde_json::from_slice(
                &fs::read(case.out.join("work/index-request.json")).expect("the request"),
            )
            .expect("JSON");
            let manifest = request["manifest"].as_str().expect("a manifest");
            let took = match (
                manifest.ends_with("rust-project.json"),
                &request["build_messages"],
            ) {
                (true, _) => "split",
                (false, Value::Null) => "native",
                (false, _) => "replay",
            };
            assert_eq!(took, name);

            // A definition, a reference into the standard library, and who made the index.
            let index = published(&case);
            let made = format!("rust-analyzer cargo {package} 0.1.0 made().");
            assert!(defines(&index, "src/lib.rs", &made), "{name}");
            assert!(refers(&index, "src/lib.rs", STRING_NEW), "{name}");
            let root = case.root.canonicalize().expect("resolvable");
            assert_eq!(
                index.metadata.project_root,
                format!("file://{}", root.display()),
                "{name}"
            );
            assert_eq!(
                index.metadata.text_document_encoding.enum_value(),
                Ok(scip::types::TextEncoding::UTF8),
                "{name}"
            );
            let maker = &index.metadata.tool_info;
            assert_eq!(
                (maker.name.as_str(), maker.version.as_str()),
                ("rust-analyzer", TOOL)
            );
            assert_eq!(
                result["tools"][1],
                serde_json::json!({"name": "rust-analyzer", "version": TOOL}),
                "{name}"
            );
        }
    }
}

/// The settings the analyser is loaded with, seen in what it indexes: every target, test
/// configuration, and rust-analyzer's own `miri` and `debug_assertions`.
#[test]
fn the_analyser_is_loaded_as_rust_analyzers_scip_command_loads_it() {
    let case = project(NATIVE);
    let output = index(&case);
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    let index = published(&case);
    assert!(refers(
        &index,
        "tests/it.rs",
        "rust-analyzer cargo plain 0.1.0 made()."
    ));
    for function in ["in_tests", "under_miri"] {
        let symbol = format!("rust-analyzer cargo plain 0.1.0 {function}().");
        assert!(defines(&index, "src/lib.rs", &symbol), "{function}");
    }
    // The child had the one allocator arena the adapter gives it.
    assert!(log.contains("MALLOC_ARENA_MAX=1\n"), "{log}");
}

/// A build script that adds a line to the file at the path written into it.
fn counting(record: &Path) -> String {
    format!(
        "use std::io::Write as _;\nfn main() {{\n    let mut record = std::fs::OpenOptions::new().create(true).append(true).open({:?}).unwrap();\n    writeln!(record, \"ran\").unwrap();\n}}\n",
        record.to_str().expect("a UTF-8 path")
    )
}

#[test]
fn a_replayed_build_does_not_run_the_build_script_again() {
    let case = project(REPLAY);
    let record = case.temp.path().join("build-script-runs");
    fs::write(case.root.join("build.rs"), counting(&record)).expect("write");
    let output = index(&case);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(result(&case)["layers"]["base"]["status"], "ok");
    assert_eq!(fs::read_to_string(&record).expect("the record"), "ran\n");
}

#[test]
fn a_command_the_adapter_does_not_have_is_not_taken_for_its_child() {
    let case = Case::new();
    let output = case
        .command(shipped_binary())
        .args(["index-bases", "request.json"])
        .output()
        .expect("the adapter runs");
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).starts_with("usage: "));
}

#[test]
fn the_installed_adapter_requires_cargo_alone() {
    let case = Case::new();
    let output = case
        .command(shipped_binary())
        .arg("describe")
        .output()
        .expect("the adapter runs");
    let manifest: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(manifest["requires"], serde_json::json!([{"tool": "cargo"}]));
}

#[test]
fn a_failure_before_the_analyser_names_no_analyser() {
    let case = project(NATIVE);
    fs::remove_file(case.root.join("Cargo.lock")).expect("remove the lockfile");
    let output = index(&case);
    assert!(output.status.success());
    let result = result(&case);
    assert_eq!(
        result["layers"]["base"]["diagnostics"][0]["code"],
        "lockfile-missing"
    );
    let tools: Vec<&str> = result["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert_eq!(tools, ["cargo"]);
    assert!(!case.out.join("index.scip").exists());
}

/// The adapter's child, asked directly.
fn child(case: &Case, request: &Path) -> Output {
    let _turn = analyser_turn();
    case.command(shipped_binary())
        .arg("index-base")
        .arg(request)
        .output()
        .expect("the adapter runs")
}

#[test]
fn the_child_refuses_a_request_it_cannot_carry_out_and_writes_nothing() {
    let case = project(NATIVE);
    let request = case.temp.path().join("request.json");
    let output = case.temp.path().join("index.scip");

    fs::write(&request, "{\"root\": 1}").expect("write");
    let refused = child(&case, &request);
    assert_eq!(refused.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("the request has no root"));

    // A project that is not there.
    fs::write(
        &request,
        serde_json::json!({
            "root": case.root,
            "manifest": case.root.join("absent/Cargo.toml"),
            "output": output,
            "sysroot": null,
            "build_messages": null,
            "set_test": true,
        })
        .to_string(),
    )
    .expect("write");
    let refused = child(&case, &request);
    assert_eq!(
        refused.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&refused.stderr)
    );
    assert!(!output.exists());
}

/// A procedural macro that calls the first of the two functions it is given when its process
/// sees nothing of the variable the adapter starts its child with, and the second otherwise.
const MACRO: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[workspace]\nmembers = [\"mac\"]\nresolver = \"3\"\n[package]\nname = \"user\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\nmac = { path = \"mac\" }\n",
    ),
    (
        "src/lib.rs",
        "pub fn unset() {}\npub fn inherited() {}\nmac::seen!(unset inherited);\n",
    ),
    (
        "mac/Cargo.toml",
        "[package]\nname = \"mac\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[lib]\nproc-macro = true\n",
    ),
    (
        "mac/src/lib.rs",
        "use proc_macro::{TokenStream, TokenTree};\n\n#[proc_macro]\npub fn seen(input: TokenStream) -> TokenStream {\n    let chosen = usize::from(std::env::var_os(\"MALLOC_ARENA_MAX\").is_some());\n    let name: TokenTree = input.into_iter().nth(chosen).unwrap();\n    let mut call: TokenStream = \"pub fn probe()\".parse().unwrap();\n    let body: TokenStream = [name].into_iter().chain(\"();\".parse::<TokenStream>().unwrap()).collect();\n    call.extend([TokenTree::Group(proc_macro::Group::new(proc_macro::Delimiter::Brace, body))]);\n    call\n}\n",
    ),
];

#[test]
fn what_the_analyser_starts_does_not_inherit_the_childs_allocator_setting() {
    let case = project(MACRO);
    let output = index(&case);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let index = published(&case);
    // The names inside the macro call, on the third line: only the one the macro used refers
    // to its function.
    let used: Vec<&str> = index
        .documents
        .iter()
        .filter(|document| document.relative_path == "src/lib.rs")
        .flat_map(|document| &document.occurrences)
        .filter(|occurrence| occurrence.range[0] == 2 && occurrence.symbol.ends_with("()."))
        .map(|occurrence| occurrence.symbol.as_str())
        .collect();
    assert_eq!(used, ["rust-analyzer cargo user 0.1.0 unset()."]);
}
