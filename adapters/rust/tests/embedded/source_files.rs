//! Which source files of a project an index accounts for: those that `include!` takes in have
//! documents, and what no document or skip accounts for is listed.

use super::*;

/// `a` takes in items and two expressions. A macro writes one of the calls that take in
/// `both.rs`. `lost.rs` is in no module, and `extra.rs` in one that the default features leave
/// out. The ignore file holds a pattern that is not one.
const FILES: &[(&str, &str)] = &[
    (".gitignore", "[z-a]\n"),
    (
        "dep/src/lib.rs",
        "pub mod a;\npub mod b;\n#[cfg(feature = \"extra\")]\nmod extra;\n",
    ),
    (
        "dep/src/a/mod.rs",
        "include!(\"taken.rs\");\npub const TOP: u8 = include!(\"value.rs\");\npub fn show() {\n    println!(\"{}\", include!(\"shown.rs\"));\n}\n",
    ),
    (
        "dep/src/a/taken.rs",
        "pub fn taken() {\n    crate::b::go();\n}\n",
    ),
    ("dep/src/a/value.rs", "crate::b::LIMIT\n"),
    ("dep/src/a/shown.rs", "crate::b::LIMIT\n"),
    (
        "dep/src/b.rs",
        "pub fn go() {}\npub const LIMIT: u8 = 1;\ninclude!(\"twice.rs\");\npub mod other {\n    fn here() {}\n    include!(\"twice.rs\");\n}\nfn here() {}\nmacro_rules! take {\n    () => {\n        include!(\"both.rs\");\n    };\n}\npub mod direct {\n    include!(\"both.rs\");\n}\npub mod written {\n    take!();\n}\ninclude!(\"items.in\");\n",
    ),
    ("dep/src/both.rs", "pub fn both() {}\n"),
    ("dep/src/items.in", "pub fn unloaded() {}\n"),
    ("dep/src/twice.rs", "pub fn twice() {\n    here();\n}\n"),
    ("dep/src/extra.rs", ""),
    ("dep/src/lost.rs", ""),
];

const PLAIN: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[workspace]\nmembers = [\"dep\"]\nresolver = \"3\"\n",
    ),
    (
        "dep/Cargo.toml",
        "[package]\nname = \"dep\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[features]\nextra = []\n",
    ),
];

/// The same package compiled in two configurations.
const TWO: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[workspace]\nmembers = [\"dep\"]\nresolver = \"3\"\n[package]\nname = \"user\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\ndep = { path = \"dep\", features = [\"normal\"] }\n[build-dependencies]\ndep = { path = \"dep\", features = [\"build\"] }\n",
    ),
    ("src/lib.rs", "pub use dep::a::taken;\n"),
    ("build.rs", "fn main() {\n    dep::a::taken();\n}\n"),
    (
        "dep/Cargo.toml",
        "[package]\nname = \"dep\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[features]\nextra = []\nnormal = []\nbuild = []\n",
    ),
];

#[test]
fn included_files_are_indexed_and_other_unaccounted_sources_are_listed() {
    for (manifests, path) in [(PLAIN, "native"), (TWO, "split")] {
        let case = project(&[manifests, FILES].concat());
        let output = index(&case);
        let log = String::from_utf8_lossy(&output.stderr);
        assert_eq!(base(&case)["status"], "ok", "{log}");
        assert_eq!(
            codes(&base(&case)),
            ["source-inventory-incomplete"],
            "{log}"
        );
        assert_eq!(path_taken(&case), path, "{log}");
        assert_eq!(
            base(&case)["skipped"],
            serde_json::json!([
                {"file": "dep/src/a/shown.rs", "code": "included-source"},
                {"file": "dep/src/a/value.rs", "code": "included-source"},
                {"file": "dep/src/both.rs", "code": "included-source"},
                {"file": "dep/src/items.in", "code": "included-source"},
                {"file": "dep/src/extra.rs", "code": "unobserved-source"},
                {"file": "dep/src/lost.rs", "code": "unobserved-source"},
            ]),
            "{path}"
        );
        let index = published(&case);
        let dep = "rust-analyzer cargo dep 0.1.0 lib/";
        let taken = "dep/src/a/taken.rs";
        assert!(
            defines(&index, taken, &format!("{dep}a/taken().")),
            "{path}"
        );
        assert!(refers(&index, taken, &format!("{dep}b/go().")), "{path}");
        let both = format!("{dep}b/direct/both().");
        assert!(defines(&index, "dep/src/both.rs", &both), "{path}");
        let twice = "dep/src/twice.rs";
        assert!(
            defines(&index, twice, &format!("{dep}b/twice().")),
            "{path}"
        );
        for here in ["b/here().", "b/other/here()."] {
            assert!(
                refers(&index, twice, &format!("{dep}{here}")),
                "{path} {here}"
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn a_file_indexed_through_a_link_is_not_listed_under_its_own_path() {
    let case = project(&[
        (
            "Cargo.toml",
            "[package]\nname = \"it\"\nedition = \"2024\"\n",
        ),
        ("src/lib.rs", "pub mod via;\n"),
        ("real/shown.rs", "pub fn shown() {}\n"),
        ("real/lost.rs", ""),
    ]);
    std::os::unix::fs::symlink("../real/shown.rs", case.root.join("src/via.rs")).expect("link");
    let output = index(&case);
    let log = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        base(&case)["skipped"],
        serde_json::json!([{"file": "real/lost.rs", "code": "unobserved-source"}]),
        "{log}"
    );
    let symbol = "rust-analyzer cargo it 0.0.0 lib/via/shown().";
    assert!(defines(&published(&case), "src/via.rs", symbol));
}
