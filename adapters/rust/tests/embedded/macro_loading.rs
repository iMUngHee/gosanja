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
