//! A path package that Cargo resolves in place of a registry package is a dependency, wherever
//! it lies. The indexer counts such a package as local; the adapter takes its documents out of
//! the index it publishes and keeps what the project's files say about its definitions.

use super::*;

const PROVIDED: &str = "rust-analyzer cargo gosanja-fixture-copy 1.0.0 provided().";

fn package(case: &Case, dir: &str, name: &str, dependencies: &str, source: &str) {
    fs::create_dir_all(case.root.join(dir).join("src")).unwrap();
    fs::write(
        case.root.join(dir).join("Cargo.toml"),
        format!(
            "[package]\nname = '{name}'\nversion = '1.0.0'\nedition = '2021'\n[dependencies]\n{dependencies}"
        ),
    )
    .unwrap();
    fs::write(case.root.join(dir).join("src/lib.rs"), source).unwrap();
}

fn document(file: &str, occurrences: Vec<Occurrence>, symbols: Vec<SymbolInformation>) -> Document {
    Document {
        relative_path: file.into(),
        language: "rust".into(),
        position_encoding: PositionEncoding::UTF8CodeUnitOffsetFromLineStart.into(),
        occurrences,
        symbols,
        ..Document::default()
    }
}

fn information(symbol: &str, name: &str) -> SymbolInformation {
    SymbolInformation {
        symbol: symbol.into(),
        display_name: name.into(),
        ..SymbolInformation::default()
    }
}

/// A workspace with a member `app`, a member that is also patched in, a path dependency kept
/// out of the workspace, and a copy of a registry package patched in from `vendor/copy`; and
/// the index an indexer that takes every path package for local gives.
fn project() -> Case {
    let case = Case::new();
    fs::remove_dir_all(&case.root).expect("remove the default fixture copy");
    fs::create_dir_all(&case.root).unwrap();
    fs::write(
        case.root.join("Cargo.toml"),
        "[workspace]\nmembers = ['app', 'member']\nexclude = ['near']\nresolver = '3'\n\
         [patch.crates-io]\n\
         gosanja-fixture-copy = { path = 'vendor/copy' }\n\
         gosanja-fixture-member = { path = 'member' }\n",
    )
    .unwrap();
    package(
        &case,
        "app",
        "app",
        "gosanja-fixture-copy = '1'\ngosanja-fixture-member = '1'\nnear = { path = '../near' }\n",
        "pub fn run() { gosanja_fixture_copy::provided(); }\n",
    );
    package(
        &case,
        "member",
        "gosanja-fixture-member",
        "",
        "pub fn kept() {}\n",
    );
    package(&case, "near", "near", "", "pub fn close() {}\n");
    package(
        &case,
        "vendor/copy",
        "gosanja-fixture-copy",
        "",
        "pub fn provided() {}\nfn unused() {}\n",
    );
    let unused = "rust-analyzer cargo gosanja-fixture-copy 1.0.0 unused().";
    let index = Index {
        documents: vec![
            document(
                "app/src/lib.rs",
                vec![
                    definition(
                        "rust-analyzer cargo app 1.0.0 run().",
                        [0, 7, 10],
                        [0, 0, 50],
                    ),
                    Occurrence {
                        symbol: PROVIDED.into(),
                        range: vec![0, 37, 45],
                        ..Occurrence::default()
                    },
                ],
                vec![information("rust-analyzer cargo app 1.0.0 run().", "run")],
            ),
            document(
                "member/src/lib.rs",
                vec![definition(
                    "rust-analyzer cargo gosanja-fixture-member 1.0.0 kept().",
                    [0, 7, 11],
                    [0, 0, 16],
                )],
                Vec::new(),
            ),
            document(
                "near/src/lib.rs",
                vec![definition(
                    "rust-analyzer cargo near 1.0.0 close().",
                    [0, 7, 12],
                    [0, 0, 17],
                )],
                Vec::new(),
            ),
            document(
                "vendor/copy/src/lib.rs",
                vec![
                    definition(PROVIDED, [0, 7, 15], [0, 0, 20]),
                    definition(unused, [1, 3, 9], [1, 0, 14]),
                ],
                vec![
                    information(PROVIDED, "provided"),
                    information(unused, "unused"),
                ],
            ),
        ],
        ..Index::parse_from_bytes(&fs::read(fixture().join("index.scip")).unwrap()).unwrap()
    };
    fs::write(
        case.root.join("index.scip"),
        index.write_to_bytes().unwrap(),
    )
    .unwrap();
    ok(&case
        .command(&case.bin.join("cargo"))
        .current_dir(&case.root)
        .args(["generate-lockfile", "--offline"])
        .output()
        .unwrap());
    case
}

#[test]
fn a_patched_in_copy_of_a_registry_package_leaves_the_published_index() {
    let case = project();
    let result = case.run(case.index().args(["--layers", "base"]));
    assert_eq!(result["layers"]["base"]["status"], "ok", "{result}");

    let published =
        Index::parse_from_bytes(&fs::read(case.out.join("index.scip")).unwrap()).unwrap();
    let documents: Vec<&str> = published
        .documents
        .iter()
        .map(|document| document.relative_path.as_str())
        .collect();
    assert_eq!(
        documents,
        ["app/src/lib.rs", "member/src/lib.rs", "near/src/lib.rs"]
    );

    // The member's reference stays, and what it refers to is described as an external symbol
    // is; a definition of the copy that nothing refers to is gone with its document.
    assert!(
        published.documents[0]
            .occurrences
            .iter()
            .any(|occurrence| occurrence.symbol == PROVIDED && occurrence.symbol_roles == 0)
    );
    let externals: Vec<(&str, &str)> = published
        .external_symbols
        .iter()
        .map(|symbol| (symbol.symbol.as_str(), symbol.display_name.as_str()))
        .collect();
    assert_eq!(externals, [(PROVIDED, "provided")]);
}

#[test]
fn the_engine_reads_the_copys_definition_as_an_external() {
    let case = project();
    symlink(
        support::adapter_binary(),
        case.bin.join("gosanja-adapter-rust"),
    )
    .expect("install the adapter");
    let out = case.temp.path().join("snapshot");
    ok(&index(&case, &case.root, &out));
    let files: Vec<Value> = table(&out, "files.jsonl")
        .into_iter()
        .map(|file| file["path"].clone())
        .collect();
    assert_eq!(
        files,
        ["app/src/lib.rs", "member/src/lib.rs", "near/src/lib.rs"]
    );
    let provided = table(&out, "externals.jsonl")
        .into_iter()
        .find(|external| {
            external["key"]
                .as_str()
                .is_some_and(|key| key.ends_with("provided()."))
        })
        .expect("an external for the copy's definition");
    assert!(
        table(&out, "relations.jsonl")
            .iter()
            .any(|relation| relation["to"] == provided["key"]),
        "no relation to {provided}"
    );
    for name in [
        "files.jsonl",
        "entities.jsonl",
        "relations.jsonl",
        "gaps.jsonl",
    ] {
        let rows = fs::read_to_string(out.join(name)).expect("a table of the snapshot");
        assert!(
            !rows.contains("vendor/copy"),
            "{name} names the copy:\n{rows}"
        );
    }
}
