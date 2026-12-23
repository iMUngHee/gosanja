//! A package Cargo compiles in two configurations: every unit publishes its symbols under the
//! package's one name, so that one item is one entity whatever the number of configurations.

use super::*;

/// The root package takes `dep` with the feature `normal` and its build script with `build`.
/// `dep` has an item that is the same in both (`given`, calling a function the two resolve
/// differently and one they resolve alike), an item at another place in each (`pick`), and
/// an item at one place whose type differs (`shaped`).
const CONFIGURED: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[workspace]\nmembers = [\"dep\"]\nresolver = \"3\"\n[package]\nname = \"user\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\ndep = { path = \"dep\", features = [\"normal\"] }\n[build-dependencies]\ndep = { path = \"dep\", features = [\"build\"] }\n",
    ),
    (
        "src/lib.rs",
        "pub fn made() {\n    dep::given();\n    dep::pick();\n}\n",
    ),
    (
        "build.rs",
        "fn main() {\n    dep::given();\n    dep::pick();\n}\n",
    ),
    (
        "dep/Cargo.toml",
        "[package]\nname = \"dep\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[features]\nnormal = []\nbuild = []\n",
    ),
    (
        "dep/src/lib.rs",
        "mod a {\n    pub fn which() {}\n}\nmod b {\n    pub fn which() {}\n}\n#[cfg(not(feature = \"build\"))]\nuse a::which;\n#[cfg(feature = \"build\")]\nuse b::which;\npub fn given() {\n    which();\n    helper();\n}\npub fn helper() {}\n#[cfg(not(feature = \"build\"))]\npub fn pick() -> u8 {\n    1\n}\n#[cfg(feature = \"build\")]\npub fn pick() -> u16 {\n    2\n}\n#[cfg(not(feature = \"build\"))]\npub type Wide = u8;\n#[cfg(feature = \"build\")]\npub type Wide = u16;\npub fn shaped() -> Wide {\n    0\n}\n",
    ),
];

const DEP: &str = "dep/src/lib.rs";

#[test]
fn an_item_compiled_in_two_configurations_is_one_symbol_with_both_configurations_facts() {
    let case = project(CONFIGURED);
    let output = index(&case);
    let log = String::from_utf8_lossy(&output.stderr);
    assert_eq!(base(&case)["status"], "ok", "{log}");
    assert_eq!(path_taken(&case), "split", "{log}");
    let index = published(&case);
    let dep = index
        .documents
        .iter()
        .find(|document| document.relative_path == DEP)
        .expect("the dependency's document");
    let at = |line: i32, definition: bool| -> Vec<&str> {
        let mut symbols: Vec<&str> = dep
            .occurrences
            .iter()
            .filter(|occurrence| {
                occurrence.range[0] == line
                    && (occurrence.symbol_roles & SymbolRole::Definition as i32 != 0) == definition
            })
            .map(|occurrence| occurrence.symbol.as_str())
            .collect();
        symbols.sort_unstable();
        symbols
    };
    assert_eq!(at(10, true), ["rust-analyzer cargo dep 0.1.0 lib/given()."]);
    assert_eq!(
        at(11, false),
        [
            "rust-analyzer cargo dep 0.1.0 lib/a/which().",
            "rust-analyzer cargo dep 0.1.0 lib/b/which()."
        ]
    );
    // The name a unit has in the graph the analyser reads stays there.
    let unit_named: Vec<&str> = index
        .documents
        .iter()
        .flat_map(|document| &document.occurrences)
        .map(|occurrence| occurrence.symbol.as_str())
        .chain(
            index
                .external_symbols
                .iter()
                .map(|symbol| symbol.symbol.as_str()),
        )
        .filter(|symbol| symbol.contains("__gosanja_unit_"))
        .collect();
    assert_eq!(unit_named, Vec::<&str>::new());
}

#[test]
fn the_engine_gives_one_entity_its_references_from_every_configuration() {
    let case = project(CONFIGURED);
    let snapshot = snapshot(&case);
    let manifest: Value =
        serde_json::from_slice(&fs::read(snapshot.join("manifest.json")).expect("a manifest"))
            .expect("JSON");
    assert_eq!(
        manifest["scopes"][0]["layers"],
        serde_json::json!({"base": "present", "syntax": "present", "calls": "present", "build": "present"})
    );

    let entities = table(&snapshot, "entities.jsonl");
    let keys = |name: &str| -> Vec<&str> {
        let mut keys: Vec<&str> = entities
            .iter()
            .filter(|entity| entity["name"] == name)
            .map(|entity| entity["key"].as_str().expect("a key"))
            .collect();
        keys.sort_unstable();
        keys
    };
    // The same item at one place: one entity, also where its type differs.
    assert_eq!(keys("given"), ["cargo:dep:lib/given()."]);
    assert_eq!(keys("shaped"), ["cargo:dep:lib/shaped()."]);
    // One name at two places: a group and a member for each place.
    assert_eq!(
        keys("pick"),
        [
            "cargo:dep:lib/pick().",
            "cargo:dep:lib/pick().~1",
            "cargo:dep:lib/pick().~2"
        ]
    );
    let places: Vec<_> = entities
        .iter()
        .filter(|entity| entity["member_of"] == "cargo:dep:lib/pick().")
        .map(|entity| entity["def"]["name"][0].as_i64())
        .collect();
    assert_eq!(places, [Some(16), Some(20)]);

    let gaps = table(&snapshot, "gaps.jsonl");
    let overlapping: Vec<_> = gaps
        .iter()
        .filter(|gap| gap["gap"] == "overlapping-bodies" && gap["file"] == DEP)
        .collect();
    assert_eq!(overlapping, Vec::<&Value>::new());

    let relations = table(&snapshot, "relations.jsonl");
    let from = |source: &str, kind: &str, src: &str| -> Vec<&str> {
        let mut ends: Vec<&str> = relations
            .iter()
            .filter(|row| row["from"] == source && row["rel"] == kind && row["src"] == src)
            .map(|row| row["to"].as_str().expect("an end"))
            .collect();
        ends.sort_unstable();
        ends
    };
    // What the item refers to in either configuration.
    assert_eq!(
        from("cargo:dep:lib/given().", "ref", "core:reference-in-body"),
        [
            "cargo:dep:lib/a/which().",
            "cargo:dep:lib/b/which().",
            "cargo:dep:lib/helper()."
        ]
    );
    // The compiler's own evidence of the calls, from the build the calls layer makes.
    assert_eq!(
        from("cargo:dep:lib/given().", "call", "adapter:rust/calls"),
        ["cargo:dep:lib/a/which().", "cargo:dep:lib/helper()."]
    );
    // A caller outside names the group where the configurations define the name apart.
    for caller in ["cargo:user:lib/made().", "cargo:user:build/main()."] {
        assert_eq!(
            from(caller, "ref", "core:reference-in-body"),
            [
                "cargo:dep:lib/",
                "cargo:dep:lib/given().",
                "cargo:dep:lib/pick()."
            ],
            "{caller}"
        );
    }
    // The two packages' three targets are all there.
    let targets = table(&snapshot, "targets.jsonl");
    assert_eq!(targets.len(), 3, "{targets:?}");
}
