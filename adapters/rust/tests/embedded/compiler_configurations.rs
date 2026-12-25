use super::*;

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
            let symbol = format!("rust-analyzer cargo {package} 0.1.0 lib/{function}().");
            defines(index, file, &symbol)
        })
        .collect()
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
    let root = plain_path(case.root.canonicalize().expect("resolvable"));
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
