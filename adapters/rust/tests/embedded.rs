//! The installed adapter analyses with the rust-analyzer libraries it is built with. These runs
//! start it on small projects written here, in an environment whose `PATH` holds `cargo`, the
//! compiler and the linker and either no `rust-analyzer` or one that records being run.

#[expect(dead_code, reason = "these runs use part of the shared harness")]
mod support;

#[path = "embedded/failed_targets.rs"]
mod failed_targets;

#[path = "embedded/unit_names.rs"]
mod unit_names;

#[path = "embedded/analyser_loading.rs"]
mod analyser_loading;

#[path = "embedded/compiler_configurations.rs"]
mod compiler_configurations;

// Shell scripts stand in for the compiler there.
#[cfg(unix)]
#[path = "embedded/compiler_toolchain.rs"]
mod compiler_toolchain;

#[path = "embedded/macro_loading.rs"]
mod macro_loading;

#[path = "embedded/local_closures.rs"]
mod local_closures;

#[path = "embedded/macro_arguments.rs"]
mod macro_arguments;

#[path = "embedded/source_files.rs"]
mod source_files;

#[path = "embedded/test_marks.rs"]
mod test_marks;

use gosanja_schema::contract::plain_path;
use protobuf::Message as _;
use scip::types::{Index, SymbolRole};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Output;
use support::{Case, shipped_binary};

const TOOL: &str = "0.0.374+gosanja.1";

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
        .command(Path::new(env!("CARGO")))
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

/// The snapshot the engine publishes for the case's project with the installed adapter and
/// every layer, validated.
fn snapshot(case: &Case) -> std::path::PathBuf {
    let snapshot = case.temp.path().join("snapshot");
    let _turn = analyser_turn();
    let run = |args: &[&std::ffi::OsStr]| {
        let output = case
            .command(support::engine())
            .args(args)
            .output()
            .expect("gosanja runs");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    run(&[
        "index".as_ref(),
        "--adapter".as_ref(),
        shipped_binary().as_os_str(),
        "--root".as_ref(),
        case.root.as_os_str(),
        "--out".as_ref(),
        snapshot.as_os_str(),
    ]);
    run(&[
        "validate".as_ref(),
        snapshot.as_os_str(),
        "--root".as_ref(),
        case.root.as_os_str(),
    ]);
    snapshot
}

/// The rows of one of a snapshot's tables.
fn table(snapshot: &Path, name: &str) -> Vec<Value> {
    fs::read_to_string(snapshot.join(name))
        .expect("a table")
        .lines()
        .map(|line| serde_json::from_str(line).expect("JSON"))
        .collect()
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
        "pub fn made() -> String {\n    String::new()\n}\n#[cfg(test)]\nfn in_tests() {}\n",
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

const STRING_NEW: &str = "rust-analyzer cargo alloc https://github.com/rust-lang/rust/library/alloc lib/string/impl#[String]new().";

#[test]
fn every_path_indexes_with_the_analyser_built_in_and_runs_none_of_the_hosts() {
    for (name, files, package) in [
        ("native", NATIVE, "plain"),
        ("replay", REPLAY, "user"),
        ("split", SPLIT, "user"),
    ] {
        // The sentinel is a shell script.
        let sentinels: &[bool] = if cfg!(unix) { &[true, false] } else { &[false] };
        for &sentinel in sentinels {
            let case = project(files);
            let record = case.temp.path().join("the-hosts-analyser-ran");
            if sentinel {
                #[cfg(unix)]
                case.stub(&format!("echo \"$@\" >> '{}'", record.display()));
            } else if cfg!(unix) {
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
            let made = format!("rust-analyzer cargo {package} 0.1.0 lib/made().");
            assert!(defines(&index, "src/lib.rs", &made), "{name}");
            assert!(refers(&index, "src/lib.rs", STRING_NEW), "{name}");
            let root = plain_path(case.root.canonicalize().expect("resolvable"));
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

/// Every occurrence of a global symbol: where it is, whether it defines, and the symbol.
fn occurrences(index: &Index) -> BTreeSet<(String, Vec<i32>, bool, String)> {
    let mut all = BTreeSet::new();
    for document in &index.documents {
        for occurrence in &document.occurrences {
            if !occurrence.symbol.starts_with("local ") {
                all.insert((
                    document.relative_path.clone(),
                    occurrence.range.clone(),
                    occurrence.symbol_roles & SymbolRole::Definition as i32 != 0,
                    occurrence.symbol.clone(),
                ));
            }
        }
    }
    all
}

#[test]
fn a_split_build_names_every_target_as_a_build_in_one_configuration_does() {
    // The package has a target of each kind, and a module file two of them compile.
    let manifest = |build: &str| {
        format!(
            "[workspace]\nmembers = [\"dep\"]\nresolver = \"3\"\n[package]\nname = \"user\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\ndep = {{ path = \"dep\", features = [\"normal\"] }}\n[build-dependencies]\ndep = {{ path = \"dep\", features = [\"{build}\"] }}\n"
        )
    };
    let [one, split] = [("normal", "replay"), ("build", "split")].map(|(features, path)| {
        let manifest = manifest(features);
        let case = project(&[
            ("Cargo.toml", &manifest),
            (
                "src/lib.rs",
                "pub mod both;\npub fn made() {\n    dep::given();\n    both::run();\n}\n",
            ),
            (
                "src/both.rs",
                "unsafe extern \"C\" {\n    fn outside();\n}\npub fn run() {\n    unsafe { outside() }\n}\n",
            ),
            (
                "src/main.rs",
                "mod both;\nfn main() {\n    both::run();\n    user::made();\n}\n",
            ),
            (
                "src/bin/two-words.rs",
                "fn main() {\n    user::made();\n}\n",
            ),
            ("examples/show.rs", "fn main() {\n    user::made();\n}\n"),
            (
                "tests/it.rs",
                "#[test]\nfn uses() {\n    user::made();\n}\n",
            ),
            SPLIT[2],
            SPLIT[3],
            SPLIT[4],
        ]);
        let output = index(&case);
        let log = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{path}: {log}");
        assert_eq!(base(&case)["status"], "ok", "{path}: {log}");
        assert_eq!(path_taken(&case), path);
        occurrences(&published(&case))
    });
    assert_eq!(one, split);
    for symbol in [
        "lib/made().",
        "shared/both/run().",
        "shared/outside().",
        "bin/user/main().",
        "bin/two-words/main().",
        "example/show/main().",
        "test/it/uses().",
        "build/main().",
    ] {
        let symbol = format!("rust-analyzer cargo user 0.1.0 {symbol}");
        assert!(
            one.iter()
                .any(|(_, _, defines, name)| *defines && *name == symbol),
            "{symbol}"
        );
    }
}

/// The path the base layer took, by the request the analyser's process was given.
fn path_taken(case: &Case) -> &'static str {
    let request: Value = serde_json::from_slice(
        &fs::read(case.out.join("work/index-request.json")).expect("a request"),
    )
    .expect("JSON");
    if request["unit"].is_string() {
        "split"
    } else if request["build_messages"].is_array() {
        "replay"
    } else {
        "native"
    }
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

fn base(case: &Case) -> Value {
    result(case)["layers"]["base"].clone()
}

fn codes(layer: &Value) -> Vec<&str> {
    layer["diagnostics"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|diagnostic| diagnostic["code"].as_str())
        .collect()
}
