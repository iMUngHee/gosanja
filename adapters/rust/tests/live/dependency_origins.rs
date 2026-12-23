use super::*;

#[test]
#[ignore = "runs real builds; run by scripts/check-live.sh"]
fn a_path_dependency_outside_the_root_is_an_external() {
    let temp = scratch();
    write(
        temp.path(),
        &[
            (
                "sibling/Cargo.toml",
                "[package]\nname = \"sibling\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
            ),
            ("sibling/src/lib.rs", "pub fn letter() -> u8 { b'a' }\n"),
            (
                "ws/Cargo.toml",
                "[workspace]\n\n[package]\nname = \"user\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nsibling = { path = \"../sibling\" }\n",
            ),
            (
                "ws/src/lib.rs",
                "pub fn uses() -> u8 { sibling::letter() }\n",
            ),
        ],
    );
    let root = temp.path().join("ws");
    lock(&root);
    let cache = scratch();
    let snap = snapshot(&root, cache.path());
    let manifest: Value =
        serde_json::from_slice(&fs::read(snap.join("manifest.json")).expect("a manifest"))
            .expect("JSON");
    assert_eq!(manifest["scopes"][0]["layers"]["base"], "present");
    let files: Vec<_> = table(&snap, "files.jsonl")
        .into_iter()
        .map(|f| f["path"].clone())
        .collect();
    assert_eq!(files, [Value::from("src/lib.rs")]);
    let syntax = table(&snap, "syntax.jsonl");
    assert!(
        syntax.iter().all(|r| r["key"]
            .as_str()
            .is_some_and(|k| k.starts_with("cargo:user:"))),
        "{syntax:?}"
    );
    let letter = table(&snap, "externals.jsonl")
        .into_iter()
        .find(|e| {
            e["key"]
                .as_str()
                .is_some_and(|k| k.starts_with("cargo:sibling:") && k.ends_with("letter()."))
        })
        .expect("an external for sibling's letter");
    assert!(
        table(&snap, "relations.jsonl")
            .iter()
            .any(|r| r["from"] == "cargo:user:lib/uses()." && r["to"] == letter["key"]),
        "no relation to {letter}"
    );
}

/// A workspace with a copy of a registry package patched in from `vendor/copy`, a member that
/// is also patched in, and a path dependency kept out of the workspace. The copy's `provided`
/// is generic, so its body, with its call of `inner`, is compiled into the member that uses it.
const PATCHED_IN_COPY: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[workspace]\nmembers = [\"app\", \"member\"]\nexclude = [\"near\"]\nresolver = \"3\"\n[patch.crates-io]\ngosanja-fixture-copy = { path = \"vendor/copy\" }\ngosanja-fixture-member = { path = \"member\" }\n",
    ),
    (
        "app/Cargo.toml",
        "[package]\nname = \"app\"\nversion = \"1.0.0\"\nedition = \"2024\"\n[dependencies]\ngosanja-fixture-copy = \"1\"\ngosanja-fixture-member = \"1\"\nnear = { path = \"../near\" }\n",
    ),
    (
        "app/src/lib.rs",
        "pub fn run() -> u8 {\n    gosanja_fixture_member::kept();\n    near::close();\n    gosanja_fixture_copy::provided::<u8>()\n}\n",
    ),
    (
        "member/Cargo.toml",
        "[package]\nname = \"gosanja-fixture-member\"\nversion = \"1.0.0\"\nedition = \"2024\"\n",
    ),
    ("member/src/lib.rs", "pub fn kept() {}\n"),
    (
        "near/Cargo.toml",
        "[package]\nname = \"near\"\nversion = \"1.0.0\"\nedition = \"2024\"\n",
    ),
    ("near/src/lib.rs", "pub fn close() {}\n"),
    (
        "vendor/copy/Cargo.toml",
        "[package]\nname = \"gosanja-fixture-copy\"\nversion = \"1.0.0\"\nedition = \"2024\"\n",
    ),
    (
        "vendor/copy/src/lib.rs",
        "pub fn provided<T: Default>() -> T {\n    inner();\n    T::default()\n}\n\npub fn inner() {}\n",
    ),
];

/// What a snapshot of [`PATCHED_IN_COPY`] has to hold, whichever way the base layer indexed it.
fn assert_the_copy_is_a_dependency(snap: &Path) {
    let mut files: Vec<String> = table(snap, "files.jsonl")
        .into_iter()
        .filter_map(|file| file["path"].as_str().map(str::to_owned))
        .filter(|path| !path.ends_with("build.rs") && !path.starts_with("shared/"))
        .collect();
    files.sort();
    assert_eq!(
        files,
        ["app/src/lib.rs", "member/src/lib.rs", "near/src/lib.rs"]
    );
    let entities = table(snap, "entities.jsonl");
    for name in ["kept().", "close()."] {
        assert!(
            entities.iter().any(|entity| entity["key"]
                .as_str()
                .is_some_and(|key| key.ends_with(name))),
            "no entity for {name}"
        );
    }
    let provided = table(snap, "externals.jsonl")
        .into_iter()
        .find(|external| {
            external["key"].as_str().is_some_and(|key| {
                key.starts_with("cargo:gosanja-fixture-copy:") && key.ends_with("provided().")
            })
        })
        .expect("an external for the copy's provided");
    assert!(
        table(snap, "relations.jsonl")
            .iter()
            .any(|relation| relation["from"] == "cargo:app:lib/run()."
                && relation["to"] == provided["key"]),
        "no relation to {provided}"
    );
    // The copy's generic body is compiled into `app`; like a registry package's, it is no
    // call of the project's that was left out.
    let gaps = fs::read_to_string(snap.join("gaps.jsonl")).expect("the gaps");
    for code in ["uncorroborated", "callee-not-indexed"] {
        assert!(!gaps.contains(code), "{gaps}");
    }
    for entry in fs::read_dir(snap).expect("the snapshot") {
        let path = entry.expect("an entry").path();
        if path
            .extension()
            .is_some_and(|extension| extension == "jsonl")
        {
            let rows = fs::read_to_string(&path).expect("a table");
            let naming: Vec<&str> = rows
                .lines()
                .filter(|row| row.contains("vendor/copy"))
                .collect();
            assert!(
                naming.is_empty(),
                "{} names the copy: {naming:?}",
                path.display()
            );
        }
    }
}

#[test]
#[ignore = "runs real builds; run by scripts/check-live.sh"]
fn a_patched_in_copy_of_a_registry_package_is_an_external() {
    let root = scratch();
    write(root.path(), PATCHED_IN_COPY);
    lock(root.path());
    let cache = scratch();
    let snap = snapshot(root.path(), cache.path());
    let manifest: Value =
        serde_json::from_slice(&fs::read(snap.join("manifest.json")).expect("a manifest"))
            .expect("JSON");
    for layer in ["base", "syntax", "calls", "build"] {
        assert_eq!(manifest["scopes"][0]["layers"][layer], "present", "{layer}");
    }
    assert_the_copy_is_a_dependency(&snap);
}

#[test]
#[ignore = "runs real builds; run by scripts/check-live.sh"]
fn a_patched_in_copy_is_an_external_in_the_split_graph_too() {
    let root = scratch();
    write(root.path(), PATCHED_IN_COPY);
    // A dependency Cargo builds twice, which makes the adapter write its split graph.
    write(
        root.path(),
        &[
            (
                "app/Cargo.toml",
                "[package]\nname = \"app\"\nversion = \"1.0.0\"\nedition = \"2024\"\n[dependencies]\ngosanja-fixture-copy = \"1\"\ngosanja-fixture-member = \"1\"\nnear = { path = \"../near\" }\nshared = { path = \"../shared\", features = [\"normal\"] }\n[build-dependencies]\nshared = { path = \"../shared\", features = [\"build\"] }\n",
            ),
            ("app/build.rs", "fn main() { shared::common(); }\n"),
            (
                "shared/Cargo.toml",
                "[package]\nname = \"shared\"\nversion = \"1.0.0\"\nedition = \"2024\"\n[features]\nnormal = []\nbuild = []\n",
            ),
            ("shared/src/lib.rs", "pub fn common() {}\n"),
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"app\", \"member\", \"shared\"]\nexclude = [\"near\"]\nresolver = \"3\"\n[patch.crates-io]\ngosanja-fixture-copy = { path = \"vendor/copy\" }\ngosanja-fixture-member = { path = \"member\" }\n",
            ),
        ],
    );
    lock(root.path());
    let (result, out) = adapter(root.path(), &[]);
    assert_eq!(base(&result)["status"], "ok", "{result}");
    let graph: Value = serde_json::from_slice(
        &fs::read(out.path().join("work/rust-project/rust-project.json")).expect("the split graph"),
    )
    .expect("JSON");
    let copy = graph["crates"]
        .as_array()
        .expect("crates")
        .iter()
        .find(|unit| {
            unit["display_name"]
                .as_str()
                .is_some_and(|name| name.starts_with("gosanja-fixture-copy"))
        })
        .expect("the copy's unit");
    assert_eq!(copy["is_workspace_member"], false);

    let cache = scratch();
    assert_the_copy_is_a_dependency(&snapshot(root.path(), cache.path()));
}
