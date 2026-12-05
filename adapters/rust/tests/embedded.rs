//! The installed adapter analyses with the rust-analyzer libraries it is built with. These runs
//! start it on small projects written here, in an environment whose `PATH` holds `cargo`, the
//! compiler and the linker and either no `rust-analyzer` or one that records being run.
#![cfg(unix)]

#[expect(dead_code, reason = "these runs use part of the shared harness")]
mod support;

#[path = "embedded/failed_targets.rs"]
mod failed_targets;

#[path = "embedded/unit_names.rs"]
mod unit_names;

use protobuf::Message as _;
use scip::types::{Index, SymbolRole};
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::Output;
use support::{Case, shipped_binary};

const TOOL: &str = "0.0.358+gosanja.3";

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

/// A constant and a local named inside a format string, beside an escaped brace.
const FORMATTED: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[package]\nname = \"plain\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    ),
    (
        "src/lib.rs",
        "pub const NAME: &str = \"a\";\npub fn said() -> String {\n    let local = 2;\n    format!(\"{NAME} {{NAME}} {local}\")\n}\n",
    ),
];

#[test]
fn a_name_written_in_a_format_string_refers_to_its_definition() {
    let case = project(FORMATTED);
    let output = index(&case);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let index = published(&case);
    // The fourth line: the name in `{NAME}` is at columns 14 to 18 and the one in `{local}`
    // at 30 to 35; `{{NAME}}` between them is text.
    let inside: Vec<(Vec<i32>, &str)> = index
        .documents
        .iter()
        .filter(|document| document.relative_path == "src/lib.rs")
        .flat_map(|document| &document.occurrences)
        .filter(|occurrence| occurrence.range[0] == 3 && occurrence.range[1] > 12)
        .filter(|occurrence| occurrence.symbol_roles == 0)
        .map(|occurrence| (occurrence.range.clone(), occurrence.symbol.as_str()))
        .collect();
    assert_eq!(
        inside,
        [
            (vec![3, 14, 18], "rust-analyzer cargo plain 0.1.0 NAME."),
            (vec![3, 30, 35], "local 0"),
        ]
    );
}

/// The settings the analyser is loaded with, seen in what it indexes: every target and the
/// test configuration.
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
    assert!(defines(
        &index,
        "src/lib.rs",
        "rust-analyzer cargo plain 0.1.0 in_tests()."
    ));
    // The child had the one allocator arena the adapter gives it.
    assert!(log.contains("MALLOC_ARENA_MAX=1\n"), "{log}");
}

/// Functions under the cfgs rust-analyzer sets by itself, on every crate or on the project's,
/// and under their negations.
const GATED: &str = "#[cfg(miri)]\npub fn under_miri() {}\n#[cfg(not(miri))]\npub fn without_miri() {}\n#[cfg(debug_assertions)]\npub fn asserting() {}\n#[cfg(not(debug_assertions))]\npub fn unasserting() {}\n#[cfg(rust_analyzer)]\npub fn under_analyser() {}\n#[cfg(not(rust_analyzer))]\npub fn without_analyser() {}\n";

const GATED_NAMES: [&str; 6] = [
    "under_miri",
    "without_miri",
    "asserting",
    "unasserting",
    "under_analyser",
    "without_analyser",
];

/// Which of [`GATED`]'s functions `file` defines for `package`.
fn gated_in(index: &Index, package: &str, file: &str) -> Vec<&'static str> {
    GATED_NAMES
        .into_iter()
        .filter(|function| {
            let symbol = format!("rust-analyzer cargo {package} 0.1.0 {function}().");
            defines(index, file, &symbol)
        })
        .collect()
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

/// Indexes `files` with [`GATED`] added to the library of `package` and says which of its
/// functions are defined, after checking that the run took `path`.
fn gated(
    files: &[(&str, &str)],
    package: &str,
    path: &str,
    more: &[(&str, &str)],
) -> Vec<&'static str> {
    let library = files
        .iter()
        .find(|(file, _)| *file == "src/lib.rs")
        .map(|(_, text)| format!("{text}{GATED}"))
        .expect("a library");
    let mut files: Vec<(&str, &str)> = files
        .iter()
        .filter(|(file, _)| *file != "src/lib.rs")
        .copied()
        .collect();
    files.push(("src/lib.rs", &library));
    files.extend_from_slice(more);
    let case = project(&files);
    let output = index(&case);
    let log = String::from_utf8_lossy(&output.stderr);
    assert_eq!(base(&case)["status"], "ok", "{log}");
    assert_eq!(path_taken(&case), path, "{log}");
    gated_in(&published(&case), package, "src/lib.rs")
}

/// What the compiler compiles in the builds the adapter observes: no `miri`, the dev
/// profile's `debug_assertions`, and no `rust_analyzer`.
const COMPILED: [&str; 3] = ["without_miri", "asserting", "without_analyser"];

#[test]
fn a_package_analysed_as_cargo_describes_it_is_not_taken_as_built_under_miri() {
    assert_eq!(gated(NATIVE, "plain", "native", &[]), COMPILED);
}

#[test]
fn a_replayed_build_is_not_taken_as_built_under_miri() {
    assert_eq!(gated(REPLAY, "user", "replay", &[]), COMPILED);
}

#[test]
fn a_build_in_several_configurations_is_not_taken_as_built_under_miri() {
    assert_eq!(gated(SPLIT, "user", "split", &[]), COMPILED);
}

#[test]
fn a_miri_the_compiler_was_given_is_kept() {
    let flags = [(
        ".cargo/config.toml",
        "[build]\nrustflags = [\"--cfg\", \"miri\"]\n",
    )];
    for (files, package, path) in [
        (NATIVE, "plain", "native"),
        (REPLAY, "user", "replay"),
        (SPLIT, "user", "split"),
    ] {
        assert_eq!(
            gated(files, package, path, &flags),
            ["under_miri", "asserting", "without_analyser"],
            "{path}"
        );
    }
}

#[test]
fn a_rust_analyzer_cfg_the_compiler_was_given_is_kept() {
    let flags = [(
        ".cargo/config.toml",
        "[build]\nrustflags = [\"--cfg\", \"rust_analyzer\"]\n",
    )];
    for (files, package, path) in [
        (NATIVE, "plain", "native"),
        (REPLAY, "user", "replay"),
        (SPLIT, "user", "split"),
    ] {
        assert_eq!(
            gated(files, package, path, &flags),
            ["without_miri", "asserting", "under_analyser"],
            "{path}"
        );
    }
}

/// A build script that gives its package the cfg `rust_analyzer`.
const GIVING: &str = "fn main() {\n    println!(\"cargo::rustc-cfg=rust_analyzer\");\n}\n";

#[test]
fn a_rust_analyzer_cfg_from_a_build_script_is_kept_when_cargo_describes_the_build() {
    // A build script takes a package off the path that needs no build, so both are replays.
    for (files, package) in [(NATIVE, "plain"), (REPLAY, "user")] {
        assert_eq!(
            gated(files, package, "replay", &[("build.rs", GIVING)]),
            ["without_miri", "asserting", "under_analyser"],
            "{package}"
        );
    }
}

#[test]
fn in_one_build_only_the_unit_the_compiler_gave_rust_analyzer_keeps_it() {
    let given = format!("pub fn kept() {{}}\n{GATED}");
    let library =
        format!("pub fn made() {{\n    dep::given();\n    given_dep::kept();\n}}\n{GATED}");
    let mut files: Vec<(&str, &str)> = SPLIT
        .iter()
        .filter(|(file, _)| !matches!(*file, "Cargo.toml" | "src/lib.rs"))
        .copied()
        .collect();
    files.extend([
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"dep\", \"given-dep\"]\nresolver = \"3\"\n[package]\nname = \"user\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\ndep = { path = \"dep\", features = [\"normal\"] }\ngiven-dep = { path = \"given-dep\" }\n[build-dependencies]\ndep = { path = \"dep\", features = [\"build\"] }\n",
        ),
        ("src/lib.rs", library.as_str()),
        (
            "given-dep/Cargo.toml",
            "[package]\nname = \"given-dep\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        ),
        ("given-dep/build.rs", GIVING),
        ("given-dep/src/lib.rs", given.as_str()),
    ]);
    let case = project(&files);
    let output = index(&case);
    let log = String::from_utf8_lossy(&output.stderr);
    assert_eq!(base(&case)["status"], "ok", "{log}");
    assert_eq!(path_taken(&case), "split", "{log}");

    // What the compiler was given, as the graph the analyser read has it.
    let graph: Value = serde_json::from_slice(
        &fs::read(case.out.join("work/rust-project/rust-project.json")).expect("the graph"),
    )
    .expect("JSON");
    let root = case.root.canonicalize().expect("resolvable");
    let given_to = |file: &str| -> Vec<bool> {
        let source = root.join(file);
        graph["crates"]
            .as_array()
            .expect("crates")
            .iter()
            .filter(|unit| unit["root_module"].as_str().map(Path::new) == Some(source.as_path()))
            .map(|unit| {
                unit["cfg"]
                    .as_array()
                    .expect("cfg")
                    .iter()
                    .any(|cfg| cfg == "rust_analyzer")
            })
            .collect()
    };
    let units = given_to("given-dep/src/lib.rs");
    assert!(
        !units.is_empty() && units.iter().all(|given| *given),
        "{units:?}"
    );
    let units = given_to("src/lib.rs");
    assert!(
        !units.is_empty() && units.iter().all(|given| !*given),
        "{units:?}"
    );

    let index = published(&case);
    assert_eq!(
        gated_in(&index, "given-dep", "given-dep/src/lib.rs"),
        ["without_miri", "asserting", "under_analyser"]
    );
    assert_eq!(gated_in(&index, "user", "src/lib.rs"), COMPILED);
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

/// A split build whose dependency resolves one name two ways, by the features each build of
/// it has; a module the member reaches through a linked directory; a module under
/// `debug_assertions`, which the analyser sets on every crate and this project's dev profile
/// turns off, so that the compiler never reads its file; and a module under `miri`, which
/// neither sets.
const VIEWS: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[workspace]\nmembers = [\"dep\"]\nresolver = \"3\"\n[package]\nname = \"user\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\ndep = { path = \"dep\", features = [\"normal\"] }\n[build-dependencies]\ndep = { path = \"dep\", features = [\"build\"] }\n[profile.dev]\ndebug-assertions = false\n",
    ),
    (
        "src/lib.rs",
        "#[path = \"via/inner.rs\"]\nmod inner;\n#[cfg(debug_assertions)]\nmod only_analyser;\n#[cfg(miri)]\nmod only_miri;\npub fn made() {\n    dep::given();\n    inner::inside();\n}\n",
    ),
    ("src/only_analyser.rs", "pub fn unseen() {}\n"),
    ("src/only_miri.rs", "pub fn unseen() {}\n"),
    ("real/inner.rs", "pub fn inside() {}\n"),
    ("build.rs", "fn main() {\n    dep::given();\n}\n"),
    (
        "dep/Cargo.toml",
        "[package]\nname = \"dep\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[features]\nnormal = []\nbuild = []\n",
    ),
    (
        "dep/src/lib.rs",
        "mod a {\n    pub fn which() {}\n}\nmod b {\n    pub fn which() {}\n}\n#[cfg(not(feature = \"build\"))]\nuse a::which;\n#[cfg(feature = \"build\")]\nuse b::which;\npub fn given() {\n    which();\n}\n",
    ),
];

#[test]
fn the_split_path_indexes_the_sources_where_they_lie() {
    let case = project(VIEWS);
    std::os::unix::fs::symlink("../real", case.root.join("src/via")).expect("link");
    let output = index(&case);
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert_eq!(result(&case)["layers"]["base"]["status"], "ok", "{log}");

    // No copy of a unit's sources: every crate root is a file of the project, and the only
    // directories of the output a crate reads are build outputs.
    let work = case.out.join("work");
    let copies: Vec<_> = fs::read_dir(&work)
        .expect("the work directory")
        .map(|entry| entry.expect("an entry").file_name())
        .filter(|name| {
            name.to_str().is_some_and(|name| {
                name.strip_prefix("unit-")
                    .is_some_and(|rest| rest.bytes().all(|byte| byte.is_ascii_digit()))
            })
        })
        .collect();
    assert_eq!(copies, Vec::<std::ffi::OsString>::new());
    let graph: Value = serde_json::from_slice(
        &fs::read(work.join("rust-project/rust-project.json")).expect("the graph"),
    )
    .expect("JSON");
    let root = case.root.canonicalize().expect("resolvable");
    let out = case.out.canonicalize().expect("resolvable");
    let crates = graph["crates"].as_array().expect("crates");
    assert!(crates.len() >= 4, "{crates:?}");
    for unit in crates {
        let source = Path::new(unit["root_module"].as_str().expect("a root module"));
        assert!(source.starts_with(&root), "{}", source.display());
        for dir in unit["source"]["include_dirs"]
            .as_array()
            .expect("directories")
        {
            let dir = Path::new(dir.as_str().expect("a directory"));
            assert!(
                dir.starts_with(&root) || dir.starts_with(out.join("work/unit-build")),
                "{}",
                dir.display()
            );
        }
    }
    assert_eq!(
        fs::read_dir(work.join("rust-project"))
            .expect("the graph's directory")
            .count(),
        1
    );

    let index = published(&case);
    let symbols_at = |file: &str, line: i32| -> Vec<&str> {
        index
            .documents
            .iter()
            .filter(|document| document.relative_path == file)
            .flat_map(|document| &document.occurrences)
            .filter(|occurrence| occurrence.range[0] == line && occurrence.symbol_roles == 0)
            .map(|occurrence| occurrence.symbol.as_str())
            .collect()
    };
    // The call of `which` in the dependency: one document, both builds' answers.
    let which = symbols_at("dep/src/lib.rs", 11);
    assert!(
        which.iter().any(|symbol| symbol.ends_with(" a/which().")),
        "{which:?}"
    );
    assert!(
        which.iter().any(|symbol| symbol.ends_with(" b/which().")),
        "{which:?}"
    );

    // The module behind the link is indexed under the path it has on disk.
    let paths: Vec<&str> = index
        .documents
        .iter()
        .map(|document| document.relative_path.as_str())
        .collect();
    assert!(
        defines(
            &index,
            "real/inner.rs",
            "rust-analyzer cargo user 0.1.0 inner/inside()."
        ),
        "{paths:?}"
    );
    assert!(
        !paths.iter().any(|path| path.starts_with("src/via")),
        "{paths:?}"
    );
    // The file the compiler never read has no document, and its `mod` item only refers.
    assert!(!paths.contains(&"src/only_analyser.rs"), "{paths:?}");
    assert_eq!(
        symbols_at("src/lib.rs", 3),
        ["rust-analyzer cargo user 0.1.0 only_analyser/"]
    );
    // A module under a cfg nothing sets is not declared at all.
    assert!(!paths.contains(&"src/only_miri.rs"), "{paths:?}");
    assert_eq!(symbols_at("src/lib.rs", 5), Vec::<&str>::new());
}

#[test]
fn a_program_indexer_is_not_given_a_split_build() {
    let case = project(SPLIT);
    let output = case
        .index()
        .args(["--layers", "base"])
        .output()
        .expect("the adapter runs");
    assert!(output.status.success());
    assert_eq!(
        result(&case)["layers"]["base"]["diagnostics"][0]["code"],
        "indexer-failed"
    );
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("a program indexer cannot index a project built in several configurations")
    );
    assert!(!case.out.join("index.scip").exists());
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

// The toolchain rule. The compiler of these runs is a script that answers for the real one,
// with another release in its version or another sysroot where the case says so.

/// The compiler the harness put on `PATH`, resolved.
fn real_compiler(case: &Case) -> std::path::PathBuf {
    fs::canonicalize(case.bin.join("rustc")).expect("the compiler")
}

/// Writes a compiler at `path` that is the real one except in what it says of itself.
fn compiler_saying(case: &Case, path: &Path, release: Option<&str>, sysroot: Option<&Path>) {
    use std::fmt::Write as _;
    use std::os::unix::fs::PermissionsExt as _;
    let real = real_compiler(case);
    let mut script = String::from("#!/bin/sh\n");
    if let Some(release) = release {
        // What the real one answers, with the release replaced; the shell prints it itself.
        let answer = std::process::Command::new(&real)
            .arg("-vV")
            .output()
            .expect("the compiler runs");
        script.push_str("if [ \"$*\" = -vV ]; then\n");
        for line in String::from_utf8(answer.stdout).expect("UTF-8").lines() {
            let line = match line.strip_prefix("release: ") {
                Some(_) => format!("release: {release}"),
                None => line.to_owned(),
            };
            writeln!(script, "echo '{line}'").expect("a string takes it");
        }
        script.push_str("exit 0; fi\n");
    }
    if let Some(sysroot) = sysroot {
        writeln!(
            script,
            "if [ \"$*\" = '--print sysroot' ]; then echo '{}'; exit 0; fi",
            sysroot.display()
        )
        .expect("a string takes it");
    }
    writeln!(script, "exec '{}' \"$@\"", real.display()).expect("a string takes it");
    let _ = fs::remove_file(path);
    fs::write(path, script).expect("write");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("mode");
}

/// What the macro server of a made-up sysroot is.
#[derive(Clone, Copy)]
enum Server {
    Real,
    Absent,
    /// A program that answers nothing the analyser understands.
    Deaf,
}

/// A sysroot of links to the real one's parts, without the standard library's sources when
/// `sources` is false, and with the macro server `server` says.
fn sysroot(case: &Case, sources: bool, server: Server) -> std::path::PathBuf {
    use std::os::unix::fs::{PermissionsExt as _, symlink};
    let real = real_compiler(case);
    let real = real.parent().and_then(Path::parent).expect("a sysroot");
    let made = case.temp.path().join("sysroot");
    let link_all = |from: &Path, to: &Path, skip: &str| {
        fs::create_dir_all(to).expect("mkdir");
        for entry in fs::read_dir(from).expect("a directory") {
            let name = entry.expect("an entry").file_name();
            if name != skip {
                symlink(from.join(&name), to.join(&name)).expect("link");
            }
        }
    };
    link_all(real, &made, "lib");
    link_all(&real.join("lib"), &made.join("lib"), "rustlib");
    link_all(
        &real.join("lib/rustlib"),
        &made.join("lib/rustlib"),
        if sources { "" } else { "src" },
    );
    let program = made.join("libexec/rust-analyzer-proc-macro-srv");
    match server {
        Server::Real => {}
        Server::Absent | Server::Deaf => {
            fs::remove_file(made.join("libexec")).expect("unlink");
            link_all(
                &real.join("libexec"),
                &made.join("libexec"),
                "rust-analyzer-proc-macro-srv",
            );
        }
    }
    if matches!(server, Server::Deaf) {
        fs::write(&program, "#!/bin/sh\necho 'not a macro server'\n").expect("write");
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("mode");
    }
    made
}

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

#[test]
fn a_compiler_older_than_the_analyser_speaks_to_fails_the_layer() {
    let case = project(REPLAY);
    compiler_saying(&case, &case.bin.join("rustc"), Some("1.89.0"), None);
    let output = index(&case);
    assert!(output.status.success());
    let layer = base(&case);
    assert_eq!(layer["status"], "failed");
    assert_eq!(codes(&layer), ["toolchain-unsupported"]);
    assert!(String::from_utf8_lossy(&output.stderr).contains("is rustc 1.89.0"));
    assert!(!case.out.join("index.scip").exists());
    // Decided before the analyser is started.
    assert_eq!(result(&case)["tools"].as_array().map(Vec::len), Some(1));
}

#[test]
fn a_compiler_the_analyser_was_not_checked_on_is_noted_and_used() {
    for release in ["1.101.0", "1.99.1-nightly"] {
        let case = project(NATIVE);
        compiler_saying(&case, &case.bin.join("rustc"), Some(release), None);
        let output = index(&case);
        let log = String::from_utf8_lossy(&output.stderr);
        let layer = base(&case);
        assert_eq!(layer["status"], "ok", "{release}: {log}");
        assert_eq!(codes(&layer), ["toolchain-untested"], "{release}");
        assert!(
            log.contains(&format!(
                "toolchain-untested: the compiler, rustc {release}, "
            )),
            "{log}"
        );
        assert!(defines(
            &published(&case),
            "src/lib.rs",
            "rust-analyzer cargo plain 0.1.0 made()."
        ));
    }
}

#[test]
fn the_compiler_judged_is_the_one_cargo_is_configured_with_on_every_path() {
    for (name, files) in [("native", NATIVE), ("replay", REPLAY), ("split", SPLIT)] {
        let case = project(files);
        // `PATH` keeps the real compiler; the project's configuration names another.
        let configured = case.temp.path().join("configured-rustc");
        compiler_saying(&case, &configured, Some("1.101.0"), None);
        fs::create_dir(case.root.join(".cargo")).expect("mkdir");
        fs::write(
            case.root.join(".cargo/config.toml"),
            format!(
                "[build]\nrustc = {:?}\n",
                configured.to_str().expect("UTF-8")
            ),
        )
        .expect("write");
        let output = index(&case);
        let log = String::from_utf8_lossy(&output.stderr);
        let layer = base(&case);
        assert_eq!(layer["status"], "ok", "{name}: {log}");
        assert_eq!(codes(&layer), ["toolchain-untested"], "{name}");
    }
}

/// A `rustup` that records what it is asked and does nothing.
fn rustup_sentinel(case: &Case) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    let record = case.temp.path().join("rustup-calls");
    let home = case.temp.path().join("cargo-home/bin");
    fs::create_dir_all(&home).expect("mkdir");
    for dir in [case.bin.as_path(), home.as_path()] {
        let program = dir.join("rustup");
        fs::write(
            &program,
            format!("#!/bin/sh\necho \"$@\" >> '{}'\nexit 1\n", record.display()),
        )
        .expect("write");
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("mode");
    }
    record
}

#[test]
fn a_sysroot_without_sources_is_noted_or_refused_and_nothing_is_installed() {
    for (name, files, package) in [("native", NATIVE, "plain"), ("replay", REPLAY, "user")] {
        let case = project(files);
        let calls = rustup_sentinel(&case);
        let bare = sysroot(&case, false, Server::Real);
        compiler_saying(&case, &case.bin.join("rustc"), None, Some(&bare));
        let output = index(&case);
        let log = String::from_utf8_lossy(&output.stderr);
        let layer = base(&case);
        assert_eq!(layer["status"], "ok", "{name}: {log}");
        assert_eq!(codes(&layer), ["sysroot-sources-missing"], "{name}");
        let index = published(&case);
        let made = format!("rust-analyzer cargo {package} 0.1.0 made().");
        assert!(defines(&index, "src/lib.rs", &made), "{name}");
        assert!(!refers(&index, "src/lib.rs", STRING_NEW), "{name}");
        let asked = fs::read_to_string(&calls).unwrap_or_default();
        assert!(
            !asked.contains("component") && !asked.contains("install"),
            "{asked}"
        );
    }

    // A build in several configurations cannot be described without them.
    let case = project(SPLIT);
    let calls = rustup_sentinel(&case);
    let bare = sysroot(&case, false, Server::Real);
    compiler_saying(&case, &case.bin.join("rustc"), None, Some(&bare));
    let output = index(&case);
    assert!(output.status.success());
    let layer = base(&case);
    assert_eq!(layer["status"], "failed");
    assert_eq!(codes(&layer), ["indexer-failed"]);
    assert!(String::from_utf8_lossy(&output.stderr).contains("rust-src"));
    assert!(!case.out.join("index.scip").exists());
    let asked = fs::read_to_string(&calls).unwrap_or_default();
    assert!(
        !asked.contains("component") && !asked.contains("install"),
        "{asked}"
    );
}

#[test]
fn macros_that_cannot_be_loaded_fail_the_layer_whatever_else_holds() {
    for (server, release) in [
        (Server::Absent, None),
        (Server::Deaf, None),
        (Server::Absent, Some("1.101.0")),
    ] {
        let case = project(MACRO);
        let made = sysroot(&case, true, server);
        compiler_saying(&case, &case.bin.join("rustc"), release, Some(&made));
        let output = index(&case);
        let log = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{log}");
        let layer = base(&case);
        assert_eq!(layer["status"], "failed", "{log}");
        assert_eq!(codes(&layer), ["proc-macro-server-unavailable"], "{log}");
        assert!(
            log.contains("procedural macros could not be loaded: mac"),
            "{log}"
        );
        assert!(!case.out.join("index.scip").exists());
    }

    // The same sysroot with its server: the macro is expanded.
    let case = project(MACRO);
    let made = sysroot(&case, true, Server::Real);
    compiler_saying(&case, &case.bin.join("rustc"), None, Some(&made));
    let output = index(&case);
    assert_eq!(
        base(&case)["status"],
        "ok",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(refers(
        &published(&case),
        "src/lib.rs",
        "rust-analyzer cargo user 0.1.0 unset()."
    ));
}

/// A workspace whose bench does not compile, so that the adapter's own check fails and the
/// analyser builds what it needs itself: a macro member nothing depends on, which it then
/// does not build, and a macro dependency that exports no macro.
const UNUSED_MACROS: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[workspace]\nmembers = [\"leaf\", \"empty\"]\nresolver = \"3\"\n[package]\nname = \"user\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\nempty = { path = \"empty\" }\n[[bench]]\nname = \"broken\"\nharness = false\n",
    ),
    ("src/lib.rs", "pub fn made() {}\n"),
    (
        "benches/broken.rs",
        "fn main() {\n    does_not_exist();\n}\n",
    ),
    (
        "leaf/Cargo.toml",
        "[package]\nname = \"leaf\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[lib]\nproc-macro = true\n",
    ),
    (
        "leaf/src/lib.rs",
        "use proc_macro::TokenStream;\n\n#[proc_macro]\npub fn same(input: TokenStream) -> TokenStream {\n    input\n}\n",
    ),
    (
        "empty/Cargo.toml",
        "[package]\nname = \"empty\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[lib]\nproc-macro = true\n",
    ),
    ("empty/src/lib.rs", ""),
];

#[test]
fn a_macro_crate_nothing_uses_or_that_exports_nothing_does_not_fail_the_layer() {
    let case = project(UNUSED_MACROS);
    let output = index(&case);
    let log = String::from_utf8_lossy(&output.stderr);
    let layer = base(&case);
    assert_eq!(layer["status"], "ok", "{log}");
    assert_eq!(codes(&layer), Vec::<&str>::new());
    let index = published(&case);
    assert!(defines(
        &index,
        "src/lib.rs",
        "rust-analyzer cargo user 0.1.0 made()."
    ));
    // The member nothing depends on is indexed all the same, from its source.
    assert!(index.documents.iter().any(|document| {
        document.relative_path == "leaf/src/lib.rs"
            && document
                .occurrences
                .iter()
                .any(|occurrence| occurrence.symbol.contains(" leaf 0.1.0 "))
    }));
}
