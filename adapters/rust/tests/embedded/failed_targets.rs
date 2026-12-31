//! A build in several configurations in which a target does not compile: the target costs
//! its own precision and the rest of the project is analysed as on a build that succeeds.

use super::*;

const MANIFEST: &str = "[workspace]\nmembers = [\"dep\"]\nresolver = \"3\"\n[package]\nname = \"user\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\ndep = { path = \"dep\", features = [\"normal\"] }\n[build-dependencies]\ndep = { path = \"dep\", features = [\"build\"] }\n";
const LIBRARY: &str = "pub fn made() -> String {\n    dep::given();\n    String::new()\n}\n";
const SCRIPT: &str = "fn main() {\n    dep::given();\n}\n";
const DEP_MANIFEST: &str = "[package]\nname = \"dep\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[features]\nnormal = []\nbuild = []\n";
const DEP: &str = "pub fn given() {}\n";
const FINE: &str = "#[test]\nfn fine() {\n    user::made();\n}\n";
/// A test that the analyser can read and the compiler rejects for its types.
const MISTYPED: &str = "fn helper() -> u8 {\n    1\n}\n#[test]\nfn broken() {\n    let text: String = helper();\n    user::made();\n    drop(text);\n}\n";
const REPAIRED: &str = "fn helper() -> u8 {\n    1\n}\n#[test]\nfn broken() {\n    let text: u8 = helper();\n    user::made();\n    drop(text);\n}\n";
/// A test the compiler stops reading before it says which files it read.
const UNPARSED: &str = "#[test]\nfn broken() {\n    let text = (;\n}\n";

const MADE: &str = "rust-analyzer cargo user 0.1.0 lib/made().";
const GIVEN: &str = "rust-analyzer cargo dep 0.1.0 lib/given().";

/// The split workspace of this file with `broken` as its second integration test and `more`
/// added or put in place of its files.
fn workspace(broken: &str, more: &[(&str, &str)]) -> Case {
    let mut files = vec![
        ("Cargo.toml", MANIFEST),
        ("src/lib.rs", LIBRARY),
        ("build.rs", SCRIPT),
        ("dep/Cargo.toml", DEP_MANIFEST),
        ("dep/src/lib.rs", DEP),
        ("tests/fine.rs", FINE),
        ("tests/broken.rs", broken),
    ];
    for (path, text) in more {
        files.retain(|(known, _)| known != path);
        files.push((path, text));
    }
    project(&files)
}

/// What a document says about symbols that have a name: the symbol, its roles and where.
/// Local symbols carry the label of their unit and are left out.
fn named(index: &Index, file: &str) -> BTreeSet<(String, i32, Vec<i32>)> {
    index
        .documents
        .iter()
        .filter(|document| document.relative_path == file)
        .flat_map(|document| &document.occurrences)
        .filter(|occurrence| !occurrence.symbol.starts_with("local "))
        .map(|occurrence| {
            (
                occurrence.symbol.clone(),
                occurrence.symbol_roles,
                occurrence.range.clone(),
            )
        })
        .collect()
}

fn documents(index: &Index) -> BTreeSet<&str> {
    index
        .documents
        .iter()
        .map(|document| document.relative_path.as_str())
        .collect()
}

/// The crates of the graph the analyser read that are rooted at `file` of the case's project,
/// each as whether `test` is among its `cfg`.
fn crates_rooted_at(case: &Case, file: &str) -> Vec<bool> {
    let graph: Value = serde_json::from_slice(
        &fs::read(case.out.join("work/rust-project/rust-project.json")).expect("the graph"),
    )
    .expect("JSON");
    let root = plain_path(case.root.canonicalize().expect("resolvable")).join(file);
    let mut found: Vec<bool> = graph["crates"]
        .as_array()
        .expect("crates")
        .iter()
        .filter(|unit| unit["root_module"].as_str().map(Path::new) == Some(root.as_path()))
        .map(|unit| {
            unit["cfg"]
                .as_array()
                .expect("cfg")
                .iter()
                .any(|cfg| cfg == "test")
        })
        .collect();
    found.sort_unstable();
    found
}

/// The healthy files of the workspace, each with a fact its document must hold.
const HEALTHY: &[(&str, &str)] = &[
    ("src/lib.rs", MADE),
    ("build.rs", GIVEN),
    ("dep/src/lib.rs", GIVEN),
    ("tests/fine.rs", MADE),
];

/// The repaired workspace's index: what the healthy files give when everything compiles.
fn control() -> Index {
    let case = workspace(REPAIRED, &[]);
    let output = index(&case);
    let log = String::from_utf8_lossy(&output.stderr);
    assert_eq!(base(&case)["status"], "ok", "{log}");
    assert_eq!(codes(&base(&case)), Vec::<&str>::new(), "{log}");
    let index = published(&case);
    for (file, symbol) in HEALTHY {
        assert!(
            named(&index, file)
                .iter()
                .any(|(found, _, _)| found == symbol),
            "{file} lacks {symbol}"
        );
    }
    index
}

#[test]
fn a_test_that_does_not_compile_is_analysed_and_the_rest_is_unchanged() {
    let control = control();
    let case = workspace(MISTYPED, &[]);
    let output = index(&case);
    let log = String::from_utf8_lossy(&output.stderr);
    let layer = base(&case);
    assert_eq!(layer["status"], "ok", "{log}");
    assert_eq!(codes(&layer), ["targets-not-compiled"], "{log}");
    let index = published(&case);
    for (file, _) in HEALTHY {
        assert_eq!(named(&index, file), named(&control, file), "{file}");
    }
    let broken = named(&index, "tests/broken.rs");
    assert!(
        broken.iter().any(|(symbol, roles, range)| {
            symbol.ends_with(" test/broken/helper().")
                && *roles == SymbolRole::Definition as i32
                && range == &[0, 3, 9]
        }),
        "{broken:?}"
    );
    assert!(
        broken
            .iter()
            .any(|(symbol, roles, range)| symbol == MADE && *roles == 0 && range == &[6, 10, 14]),
        "{broken:?}"
    );
    assert!(
        log.contains("did not compile and was analysed: user test \"broken\""),
        "{log}"
    );

    // Per unit, as on a build that succeeds: the analyser was given the graph, and the failed
    // test is one crate of it.
    let request = fs::read_to_string(case.out.join("work/index-request.json")).expect("a request");
    assert!(request.contains("rust-project.json"), "{request}");
    assert_eq!(crates_rooted_at(&case, "tests/broken.rs"), [true]);
}

#[test]
fn a_test_the_compiler_could_not_read_is_dropped_alone() {
    let control = control();
    let gated = format!(
        "{MANIFEST}[features]\nextra = []\n[[bin]]\nname = \"gated\"\npath = \"src/gated.rs\"\nrequired-features = [\"extra\"]\n"
    );
    let case = workspace(
        &format!("mod support;\n{UNPARSED}"),
        &[
            ("Cargo.toml", &gated),
            ("src/gated.rs", "fn main() {}\n"),
            ("tests/support/mod.rs", ""),
        ],
    );
    let output = index(&case);
    let log = String::from_utf8_lossy(&output.stderr);
    let layer = base(&case);
    assert_eq!(layer["status"], "ok", "{log}");
    assert_eq!(codes(&layer), ["targets-not-compiled"], "{log}");
    // The log names the broken test and says nothing of the other two.
    assert_eq!(
        layer["skipped"],
        serde_json::json!([
            {"file": "src/gated.rs", "code": "unobserved-source"},
            {"file": "tests/support/mod.rs", "code": "unobserved-source"},
        ]),
        "{log}"
    );
    let index = published(&case);
    assert!(!documents(&index).contains("tests/broken.rs"));
    for (file, _) in HEALTHY {
        assert_eq!(named(&index, file), named(&control, file), "{file}");
    }
    assert!(
        log.contains("did not compile and could not be analysed: user test \"broken\""),
        "{log}"
    );
    assert_eq!(
        crates_rooted_at(&case, "tests/broken.rs"),
        Vec::<bool>::new()
    );
}

/// A member library with a type error and a member that depends on it.
const BLOCKED: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[workspace]\nmembers = [\"dep\", \"mid\", \"top\"]\nresolver = \"3\"\n[package]\nname = \"user\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\ndep = { path = \"dep\", features = [\"normal\"] }\n[build-dependencies]\ndep = { path = \"dep\", features = [\"build\"] }\n",
    ),
    (
        "mid/Cargo.toml",
        "[package]\nname = \"mid\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    ),
    (
        "mid/src/lib.rs",
        "pub fn middle() -> u8 {\n    String::new()\n}\n",
    ),
    (
        "top/Cargo.toml",
        "[package]\nname = \"top\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\nmid = { path = \"../mid\" }\n",
    ),
    (
        "top/src/lib.rs",
        "mod leaf;\npub fn upper() -> u8 {\n    mid::middle()\n}\n",
    ),
    ("top/src/leaf.rs", ""),
];

#[test]
fn a_library_that_does_not_compile_is_analysed_and_what_waited_for_it_is_named() {
    let case = workspace(REPAIRED, BLOCKED);
    let output = index(&case);
    let log = String::from_utf8_lossy(&output.stderr);
    let layer = base(&case);
    assert_eq!(layer["status"], "ok", "{log}");
    assert_eq!(codes(&layer), ["targets-not-compiled"], "{log}");
    // As a library and as its test harness.
    assert_eq!(crates_rooted_at(&case, "mid/src/lib.rs"), [false, true]);
    let index = published(&case);
    assert!(defines(
        &index,
        "mid/src/lib.rs",
        "rust-analyzer cargo mid 0.1.0 lib/middle()."
    ));
    assert!(defines(&index, "src/lib.rs", MADE));
    // Nothing compiled `top`, whose library is a required root: the layer is ok without it.
    assert!(!documents(&index).contains("top/src/lib.rs"));
    assert_eq!(
        layer["skipped"],
        serde_json::json!([{"file": "top/src/leaf.rs", "code": "unobserved-source"}])
    );
    assert!(
        log.contains("no compiler invocation was matched to: top lib \"top\""),
        "{log}"
    );
}

#[test]
fn a_project_none_of_whose_members_could_be_analysed_still_fails() {
    // `dep` lies under the root and outside the workspace, so its documents are the
    // project's and no member's.
    let case = workspace(
        REPAIRED,
        &[
            (
                "Cargo.toml",
                "[workspace]\nexclude = [\"dep\"]\nresolver = \"3\"\n[package]\nname = \"user\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\ndep = { path = \"dep\", features = [\"normal\"] }\n[build-dependencies]\ndep = { path = \"dep\", features = [\"build\"] }\n",
            ),
            ("src/lib.rs", "pub fn made() -> String {\n    (;\n}\n"),
        ],
    );
    let output = index(&case);
    let log = String::from_utf8_lossy(&output.stderr);
    let layer = base(&case);
    assert_eq!(layer["status"], "failed", "{log}");
    assert_eq!(codes(&layer), ["index-incomplete"], "{log}");
    assert!(log.contains("no document of a workspace member"), "{log}");
    assert!(!case.out.join("index.scip").exists());
    // The split path was taken and the analyser did write the dependency's document.
    let request = fs::read_to_string(case.out.join("work/index-request.json")).expect("a request");
    assert!(request.contains("rust-project.json"), "{request}");
    let staged =
        Index::parse_from_bytes(&fs::read(case.out.join("work/index.scip")).expect("staged"))
            .expect("SCIP");
    assert!(documents(&staged).contains("dep/src/lib.rs"));
}

#[test]
fn a_failure_that_hides_the_configurations_takes_the_plain_path() {
    let case = workspace(
        REPAIRED,
        &[(
            "dep/src/lib.rs",
            "pub fn given() -> u8 {\n    String::new()\n}\n",
        )],
    );
    let output = index(&case);
    let log = String::from_utf8_lossy(&output.stderr);
    let layer = base(&case);
    assert_eq!(layer["status"], "ok", "{log}");
    assert_eq!(codes(&layer), Vec::<&str>::new(), "{log}");
    let request = fs::read_to_string(case.out.join("work/index-request.json")).expect("a request");
    assert!(!request.contains("rust-project.json"), "{request}");
    assert!(defines(&published(&case), "src/lib.rs", MADE));
}

#[test]
fn a_build_script_that_fails_when_run_is_said_in_cargos_words() {
    let case = workspace(
        REPAIRED,
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"dep\", \"made\"]\nresolver = \"3\"\n[package]\nname = \"user\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\ndep = { path = \"dep\", features = [\"normal\"] }\n[build-dependencies]\ndep = { path = \"dep\", features = [\"build\"] }\n",
            ),
            (
                "made/Cargo.toml",
                "[package]\nname = \"made\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            ),
            (
                "made/build.rs",
                "fn main() {\n    println!(\"cargo:rerun-if-changed=input\");\n    println!(\"cargo:warning=old\");\n    std::process::exit(7);\n}\n",
            ),
            ("made/src/lib.rs", "pub fn out() {}\n"),
        ],
    );
    let output = index(&case);
    let log = String::from_utf8_lossy(&output.stderr);
    let layer = base(&case);
    assert_eq!(layer["status"], "ok", "{log}");
    assert_eq!(codes(&layer), ["targets-not-compiled"], "{log}");
    assert!(log.contains("failed to run custom build command"), "{log}");
    assert!(log.contains("  cargo:warning=old\n"), "{log}");
    assert!(!log.contains("cargo:rerun-if-changed"), "{log}");
    assert!(
        log.contains("no compiler invocation was matched to: made lib \"made\""),
        "{log}"
    );
    let index = published(&case);
    assert!(defines(&index, "src/lib.rs", MADE));
    assert!(documents(&index).contains("made/build.rs"));
    assert!(!documents(&index).contains("made/src/lib.rs"));
}

#[test]
fn the_engine_publishes_the_project_with_the_target_that_does_not_compile() {
    let case = workspace(MISTYPED, &[]);
    let snapshot = snapshot(&case);
    let manifest: Value =
        serde_json::from_slice(&fs::read(snapshot.join("manifest.json")).expect("a manifest"))
            .expect("JSON");
    assert_eq!(
        manifest["scopes"][0]["layers"],
        serde_json::json!({"base": "present", "syntax": "present", "calls": "present", "build": "present"})
    );
    let gaps = table(&snapshot, "gaps.jsonl");
    for layer in ["base", "build"] {
        assert!(
            gaps.iter().any(|gap| gap["gap"] == "layer-diagnostic"
                && gap["layer"] == layer
                && gap["code"] == "targets-not-compiled"),
            "{gaps:?}"
        );
    }
    assert!(
        !gaps.iter().any(|gap| gap["code"] == "test-rows-incomplete"),
        "{gaps:?}"
    );
    let files = table(&snapshot, "files.jsonl");
    for path in ["tests/broken.rs", "tests/fine.rs"] {
        assert!(
            files
                .iter()
                .any(|file| file["path"] == path && file["test"] == "target"),
            "{files:?}"
        );
    }
    let entities = table(&snapshot, "entities.jsonl");
    assert!(
        entities
            .iter()
            .any(|entity| entity["name"] == "helper" && entity["def"]["file"] == "tests/broken.rs"),
        "{entities:?}"
    );
}

#[cfg(unix)]
#[test]
fn the_check_that_captures_the_build_is_asked_to_go_on_after_a_failure() {
    use std::os::unix::fs::PermissionsExt as _;
    let case = project(REPLAY);
    let cargo = case.bin.join("cargo");
    let real = fs::canonicalize(&cargo).expect("cargo");
    let log = case.temp.path().join("cargo-arguments");
    fs::remove_file(&cargo).expect("unlink");
    fs::write(
        &cargo,
        format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\nexec '{}' \"$@\"\n",
            log.display(),
            real.display()
        ),
    )
    .expect("write");
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).expect("mode");
    let output = index(&case);
    assert_eq!(
        base(&case)["status"],
        "ok",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let asked = fs::read_to_string(log).expect("the log");
    let checks: Vec<_> = asked
        .lines()
        .filter(|line| line.starts_with("check "))
        .collect();
    assert_eq!(
        checks,
        ["check --workspace --all-targets --locked --keep-going --message-format=json"]
    );
}
