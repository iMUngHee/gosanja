use super::*;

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
            (vec![3, 14, 18], "rust-analyzer cargo plain 0.1.0 lib/NAME."),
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
        "rust-analyzer cargo plain 0.1.0 lib/made()."
    ));
    assert!(defines(
        &index,
        "src/lib.rs",
        "rust-analyzer cargo plain 0.1.0 lib/in_tests()."
    ));
    // The child had the one allocator arena the adapter gives it.
    assert!(log.contains("MALLOC_ARENA_MAX=1\n"), "{log}");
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
#[cfg(unix)]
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

#[cfg(unix)]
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
    let root = plain_path(case.root.canonicalize().expect("resolvable"));
    let out = plain_path(case.out.canonicalize().expect("resolvable"));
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
        which
            .iter()
            .any(|symbol| symbol.ends_with(" lib/a/which().")),
        "{which:?}"
    );
    assert!(
        which
            .iter()
            .any(|symbol| symbol.ends_with(" lib/b/which().")),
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
            "rust-analyzer cargo user 0.1.0 lib/inner/inside()."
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
        ["rust-analyzer cargo user 0.1.0 lib/only_analyser/"]
    );
    // A module under a cfg nothing sets is not declared at all.
    assert!(!paths.contains(&"src/only_miri.rs"), "{paths:?}");
    assert_eq!(symbols_at("src/lib.rs", 5), Vec::<&str>::new());
}

#[cfg(unix)]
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

#[test]
fn a_target_selects_the_module_and_filters_inactive_references_even_in_base_only() {
    let files = [
        FORMATTED[0],
        (
            "src/lib.rs",
            concat!(
                "pub fn used() {}\n",
                "#[cfg(windows)] mod windows;\n",
                "#[cfg(unix)] mod posix;\n",
                "const _: char = 'é'; #[cfg(windows)] pub fn on_win() { used(); }\n",
                "#[cfg_attr(unix, cfg(windows))] pub fn win_only() {}\n",
                "#[cfg(feature = \"extra\")] fn optional() {}\n",
                "#[cfg(all(windows, feature = \"extra\"))] fn optional_windows() {}\n",
            ),
        ),
        ("src/windows.rs", "pub fn call() { super::used(); }"),
        ("src/posix/mod.rs", "pub fn other() {}"),
    ];
    for (target, active, inactive) in [
        (
            "x86_64-unknown-linux-gnu",
            "src/posix/mod.rs",
            "src/windows.rs",
        ),
        (
            "x86_64-pc-windows-gnu",
            "src/windows.rs",
            "src/posix/mod.rs",
        ),
    ] {
        let case = project(&files);
        let _turn = analyser_turn();
        let output = case
            .command(shipped_binary())
            .arg("index")
            .arg("--root")
            .arg(&case.root)
            .arg("--out")
            .arg(&case.out)
            .args(["--layers", "base", "--target", target])
            .output()
            .expect("adapter");
        let report = result(&case);
        assert_eq!(
            report["context"]["target"],
            target,
            "{report} {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            report["layers"]["base"]["skipped"],
            serde_json::json!([{"file":inactive,"code":"build-constraint"}])
        );
        let index = published(&case);
        assert!(index.documents.iter().any(|d| d.relative_path == active));
        let root = index
            .documents
            .iter()
            .find(|d| d.relative_path == "src/lib.rs")
            .unwrap();
        let observed = root
            .occurrences
            .iter()
            .any(|o| o.range[0] == 3 && o.symbol.ends_with("used()."));
        assert_eq!(observed, target.contains("windows"));
        if observed {
            assert!(report.get("inactive").is_none());
        } else {
            let regions = report["inactive"].as_array().expect("inactive regions");
            assert_eq!(regions.len(), 2, "{regions:?}");
            assert_eq!(regions[0][1], 3);
            assert_eq!(regions[0][2], 21);
            assert_eq!(regions[1][1], 4);
        }
    }
}

#[test]
fn platform_exclusions_follow_modules_and_distinguish_macro_arms() {
    let case = project(&[
        FORMATTED[0],
        (
            "src/lib.rs",
            concat!(
                "#[cfg(windows)] mod win;\n",
                "#[cfg_attr(windows, path = \"win_impl.rs\")]\n",
                "#[cfg_attr(unix, path = \"unix_impl.rs\")] mod imp;\n",
                "mod inner;\n",
                "cfg_select! { windows => { pub fn windows() {} } _ => { pub fn other() {} } }\n",
                "mod normal;\n",
                "pub fn used() {}\n",
                "macro_rules! cfg_if { (if #[cfg($m:meta)] { $($a:item)* } else { $($b:item)* }) => { $(#[cfg($m)] $a)* $(#[cfg(not($m))] $b)* } }\n",
                "cfg_if! { if #[cfg(windows)] { pub fn f() { used() } mod extra; } else { pub fn f() {} } }\n",
            ),
        ),
        (
            "src/win.rs",
            "mod deep; cfg_select! { windows => { mod sub; } _ => {} } #[cfg(feature=\"optional\")] mod optional;",
        ),
        ("src/win/deep.rs", "#[path = \"../win.rs\"] mod cycle;"),
        ("src/win/optional.rs", "pub fn optional() {}"),
        ("src/win_impl.rs", "pub fn w() {}"),
        ("src/unix_impl.rs", "pub fn u() {}"),
        ("src/win/sub.rs", "pub fn sub() {}"),
        ("src/extra.rs", "pub fn extra() {}"),
        (
            "tests/platform.rs",
            "#![cfg(windows)]\n#[test] fn target() {}",
        ),
        ("src/inner.rs", "#![cfg(windows)]\npub fn hidden() {}"),
        ("src/normal.rs", "pub fn shown() {}"),
    ]);
    let _turn = analyser_turn();
    let output = case
        .command(shipped_binary())
        .arg("index")
        .arg("--root")
        .arg(&case.root)
        .arg("--out")
        .arg(&case.out)
        .args(["--layers", "base", "--target", "x86_64-unknown-linux-gnu"])
        .output()
        .expect("adapter");
    let report = result(&case);
    assert!(output.status.success(), "{report}");
    let skipped = |code: &str| {
        report["layers"]["base"]["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|skip| skip["code"] == code)
            .map(|skip| skip["file"].as_str().unwrap())
            .collect::<Vec<_>>()
    };
    // The feature, not the platform alone, decides about this one.
    assert_eq!(skipped("unobserved-source"), ["src/win/optional.rs"]);
    assert_eq!(
        skipped("build-constraint"),
        [
            "src/extra.rs",
            "src/inner.rs",
            "src/win.rs",
            "src/win/deep.rs",
            "src/win/sub.rs",
            "src/win_impl.rs",
            "tests/platform.rs",
        ]
    );
    let regions = report["inactive"].as_array().expect("excluded arms");
    assert_eq!(regions.len(), 2);
    assert_eq!(regions[0], serde_json::json!(["src/lib.rs", 4, 25, 4, 48]));
    assert_eq!(regions[1][1], 8);
    let index = published(&case);
    let root = index
        .documents
        .iter()
        .find(|d| d.relative_path == "src/lib.rs")
        .unwrap();
    assert!(
        !root
            .occurrences
            .iter()
            .any(|o| o.range[0] == 8 && o.symbol.ends_with("used()."))
    );
}
