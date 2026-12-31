use super::*;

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
    assert_eq!(used, ["rust-analyzer cargo user 0.1.0 lib/unset()."]);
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
        "rust-analyzer cargo user 0.1.0 lib/made()."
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

/// A dependency with a feature for another one that it does not take: Cargo lists `absent` and
/// the macro crate below it among the packages and builds neither.
const PLANNED_OUT: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[workspace]\nexclude = [\"outside\"]\n[package]\nname = \"user\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\nkit = { path = \"outside/kit\" }\n",
    ),
    ("src/lib.rs", "pub fn made() -> u8 {\n    kit::one()\n}\n"),
    (
        "outside/kit/Cargo.toml",
        "[package]\nname = \"kit\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[features]\ndefault = [\"std\"]\nstd = [\"absent?/std\"]\n[dependencies]\nabsent = { path = \"../absent\", optional = true }\n",
    ),
    ("outside/kit/src/lib.rs", "pub fn one() -> u8 {\n    1\n}\n"),
    (
        "outside/absent/Cargo.toml",
        "[package]\nname = \"absent\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[features]\nstd = []\n[dependencies]\nderive = { path = \"../derive\" }\n",
    ),
    ("outside/absent/src/lib.rs", "derive::nothing!();\n"),
    (
        "outside/derive/Cargo.toml",
        "[package]\nname = \"derive\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[lib]\nproc-macro = true\n",
    ),
    (
        "outside/derive/src/lib.rs",
        "use proc_macro::TokenStream;\n\n#[proc_macro]\npub fn nothing(_: TokenStream) -> TokenStream {\n    TokenStream::new()\n}\n",
    ),
];

#[test]
fn a_macro_crate_that_cargo_did_not_plan_to_build_does_not_fail_the_layer() {
    let case = project(PLANNED_OUT);
    let output = index(&case);
    let log = String::from_utf8_lossy(&output.stderr);
    let layer = base(&case);
    assert_eq!(layer["status"], "ok", "{log}");
    assert_eq!(codes(&layer), Vec::<&str>::new());
    assert!(
        log.contains("that Cargo lists and does not build for this project: derive\n"),
        "{log}"
    );
    let one = published(&case)
        .documents
        .iter()
        .flat_map(|document| &document.occurrences)
        .any(|occurrence| occurrence.symbol == "rust-analyzer cargo kit 0.1.0 lib/one().");
    assert!(one, "{log}");
}

/// A project that calls a macro whose crate does not compile.
const BROKEN_MACRO: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[workspace]\nexclude = [\"outside\"]\n[package]\nname = \"user\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\nderive = { path = \"outside/derive\" }\n",
    ),
    ("src/lib.rs", "derive::nothing!();\n"),
    (
        "outside/derive/Cargo.toml",
        "[package]\nname = \"derive\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[lib]\nproc-macro = true\n",
    ),
    (
        "outside/derive/src/lib.rs",
        "use proc_macro::TokenStream;\n\n#[proc_macro]\npub fn nothing(_: TokenStream) -> TokenStream {\n    does_not_exist()\n}\n",
    ),
];

#[test]
fn a_macro_crate_that_does_not_compile_fails_the_layer() {
    let case = project(BROKEN_MACRO);
    let output = index(&case);
    let log = String::from_utf8_lossy(&output.stderr);
    let layer = base(&case);
    assert_eq!(layer["status"], "failed", "{log}");
    assert_eq!(codes(&layer), ["proc-macro-server-unavailable"], "{log}");
    assert!(log.contains("derive: proc-macro not yet built"), "{log}");
}
