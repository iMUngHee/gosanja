use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use gosanja_schema::compat::{self, Version};
use gosanja_schema::contract::CONTRACT_VERSION;
use gosanja_schema::snapshot::{FORMAT, GapKind, LayerState, SCHEMA_VERSION};
use serde_json::{Value, json};

use super::support::{Schemas, repository, to_value};

/// The marker and the schema version of a diff, as `spec/diff.md` states them.
const DIFF_FORMAT: &str = "gosanja-diff";
const DIFF_SCHEMA: &str = "0.12";

#[test]
fn the_interfaces_are_at_their_current_versions() {
    assert_eq!(CONTRACT_VERSION.to_string(), "0.9");
    assert_eq!(SCHEMA_VERSION.to_string(), "0.11");
    assert_eq!(
        gosanja_schema::diff::SCHEMA_VERSION.to_string(),
        DIFF_SCHEMA
    );
    assert_eq!(to_value(&GapKind::SkippedFile), json!("skipped-file"));
    assert_eq!(
        to_value(&GapKind::LayerDiagnostic),
        json!("layer-diagnostic")
    );
    assert_eq!(to_value(&LayerState::NotRequested), json!("not-requested"));
}

#[test]
fn only_optional_layers_may_be_not_requested() {
    let schemas = Schemas::load();
    let layers = |base: &str, syntax: &str, calls: &str| json!({"base": base, "syntax": syntax, "calls": calls, "build": "not-requested"});
    let snapshot = |layers: Value| {
        json!({
            "format": FORMAT,
            "schema": SCHEMA_VERSION.to_string(),
            "tool": {"name": "gosanja", "version": "0.2.0"},
            "project": {"name": "demo"},
            "scopes": [{"path": ".", "indexers": [], "layers": layers, "builds": []}],
            "counts": {"files": 0, "entities": 0, "externals": 0, "relations": 0,
                       "syntax": 0, "gaps": 0, "targets": 0, "dropped_local_references": 0}
        })
    };
    let side = |layers: Value| {
        json!({
            "schema": SCHEMA_VERSION.to_string(),
            "project": {"name": "demo"},
            "layers": layers,
            "builds": [],
            "counts": {"files": 0, "entities": 0, "externals": 0, "relations": 0,
                       "syntax": 0, "gaps": 0, "targets": 0, "dropped_local_references": 0},
            "gaps": {}
        })
    };
    let diff = |old: Value| {
        let present = layers("present", "present", "present");
        json!({
            "format": DIFF_FORMAT,
            "schema": DIFF_SCHEMA,
            "tool": {"name": "gosanja", "version": "0.2.0"},
            "weights": {"name": 30, "file": 18, "parents": 18, "size": 12,
                        "outgoing": 13, "incoming": 9, "threshold": 500_000},
            "old": side(old),
            "new": side(present),
            "counts": {"entities": {"added": 0, "removed": 0, "changed": 0, "rekeyed": 0},
                       "externals": {"added": 0, "removed": 0, "rekeyed": 0},
                       "relations": {"added": 0, "removed": 0},
                       "candidates": 0},
            "packages_added": [],
            "packages_removed": [],
            "not_compared": []
        })
    };
    let accepted = [
        layers("present", "not-requested", "present"),
        layers("present", "present", "not-requested"),
        layers("present", "not-requested", "not-requested"),
        layers("failed", "not-requested", "absent"),
    ];
    let mut without_build = layers("present", "present", "present");
    without_build.as_object_mut().unwrap().remove("build");
    let mut build_skipped = layers("present", "present", "present");
    build_skipped["build"] = json!("skipped");
    let refused = [
        without_build,
        build_skipped,
        layers("not-requested", "present", "present"),
        layers("present", "skipped", "present"),
        layers("present", "present", "requested"),
    ];
    for l in accepted {
        schemas.assert_valid("snapshot-manifest", &snapshot(l.clone()));
        schemas.assert_valid("diff-manifest", &diff(l));
    }
    for l in refused {
        schemas.assert_invalid("snapshot-manifest", &snapshot(l.clone()));
        schemas.assert_invalid("diff-manifest", &diff(l));
    }
}

#[test]
fn diff_schema_version_accepts_its_own_and_refuses_earlier_ones() {
    use gosanja_schema::diff::SCHEMA_VERSION as DIFF_VERSION;
    let path = repository().join("spec/examples/diff-basic/manifest.json");
    let current: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(current["schema"], DIFF_SCHEMA);
    assert_eq!(current["old"]["schema"], "0.11");
    assert_eq!(current["new"]["schema"], "0.11");
    let writer = |manifest: &Value| {
        manifest["schema"]
            .as_str()
            .unwrap()
            .parse::<Version>()
            .unwrap()
    };
    assert_eq!(
        compat::accept(DIFF_VERSION, writer(&current)),
        Ok(compat::Acceptance::Full)
    );
    let mut previous = current;
    for version in ["0.9", "0.10"] {
        previous["schema"] = json!(version);
        let writer = writer(&previous);
        assert_eq!(
            compat::accept(DIFF_VERSION, writer),
            Err(compat::Refusal::UnstableMinor {
                reader: DIFF_VERSION,
                writer
            })
        );
    }
}

/// What a directory with a `manifest.json` holds, told by the manifest's `format`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Output {
    Snapshot,
    Diff,
}

impl Output {
    fn of(manifest: &Value, directory: &Path) -> Self {
        match manifest["format"].as_str() {
            Some(FORMAT) => Self::Snapshot,
            Some(DIFF_FORMAT) => Self::Diff,
            other => panic!("{}: unknown format {other:?}", directory.display()),
        }
    }

    /// Every file of the directory, with the schema of its rows.
    fn files(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Snapshot => &[
                ("manifest.json", "snapshot-manifest"),
                ("files.jsonl", "file"),
                ("entities.jsonl", "entity"),
                ("externals.jsonl", "external"),
                ("relations.jsonl", "relation"),
                ("syntax.jsonl", "syntax"),
                ("gaps.jsonl", "gap"),
                ("targets.jsonl", "target"),
            ],
            Self::Diff => &[
                ("manifest.json", "diff-manifest"),
                ("entities.jsonl", "diff-entity"),
                ("externals.jsonl", "diff-external"),
                ("relations.jsonl", "diff-relation"),
                ("candidates.jsonl", "diff-candidate"),
            ],
        }
    }

    fn schema(self) -> String {
        match self {
            Self::Snapshot => SCHEMA_VERSION.to_string(),
            Self::Diff => DIFF_SCHEMA.to_owned(),
        }
    }
}

/// Every directory under `spec/examples` and `fixtures`, down to three levels, that holds a
/// `manifest.json`: a fixture's `expected`, each side's `old/expected` and `new/expected`, and
/// a frozen pair of snapshots side by side.
fn output_directories() -> Vec<(PathBuf, Output)> {
    fn visit(directory: &Path, depth: u32, found: &mut Vec<(PathBuf, Output)>) {
        let manifest = directory.join("manifest.json");
        if manifest.is_file() {
            let text = fs::read_to_string(&manifest).expect("manifest is readable");
            let value: Value = serde_json::from_str(&text).expect("manifest is JSON");
            found.push((directory.to_path_buf(), Output::of(&value, directory)));
            return;
        }
        if depth == 0 {
            return;
        }
        let Ok(entries) = fs::read_dir(directory) else {
            return;
        };
        for entry in entries {
            let path = entry.expect("readable directory entry").path();
            if path.is_dir() {
                visit(&path, depth - 1, found);
            }
        }
    }
    let root = repository();
    let mut found = Vec::new();
    for parent in ["spec/examples", "fixtures"] {
        visit(&root.join(parent), 3, &mut found);
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

#[test]
fn outputs_in_the_repository_pass_the_schemas() {
    let schemas = Schemas::load();
    let directories = output_directories();
    let root = repository();
    for (expected, kind) in [
        ("spec/examples/rust-basic", Output::Snapshot),
        ("spec/examples/diff-basic", Output::Diff),
        ("fixtures/diff-basic/expected", Output::Diff),
        ("fixtures/diff-basic/old/expected", Output::Snapshot),
        ("fixtures/diff-basic/new/expected", Output::Snapshot),
        ("fixtures/diff-public/v0.20.0", Output::Snapshot),
        ("fixtures/diff-public/v0.21.0", Output::Snapshot),
        ("fixtures/multi-language/expected", Output::Snapshot),
        ("fixtures/multi-language/expected-partial", Output::Snapshot),
        ("fixtures/multi-language/expected-diff", Output::Diff),
    ] {
        assert!(
            directories
                .iter()
                .any(|(d, k)| d.ends_with(expected) && *k == kind),
            "{expected} must be found as a {kind:?}, found {directories:?}"
        );
    }
    for (directory, kind) in directories {
        let frozen = directory.starts_with(root.join("fixtures/diff-public"));
        if frozen || kind == Output::Diff {
            assert!(
                !directory.join("targets.jsonl").exists(),
                "{}",
                directory.display()
            );
        }
        for (name, schema) in kind.files() {
            if frozen && *name == "targets.jsonl" {
                continue;
            }
            let path = directory.join(name);
            let text = fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("{} must exist: {e}", path.display()));
            if *name == "manifest.json" {
                let manifest: Value = serde_json::from_str(&text).expect("manifest is JSON");
                if frozen {
                    // Frozen inputs keep the schema they were measured at, which the
                    // reader of the current minor refuses.
                    assert_eq!(manifest["schema"], json!("0.2"), "{}", path.display());
                    let stamped: Version = "0.2".parse().expect("a version");
                    assert!(
                        compat::accept(SCHEMA_VERSION, stamped).is_err(),
                        "{} must be refused by the current reader",
                        path.display()
                    );
                } else {
                    schemas.assert_valid(schema, &manifest);
                    let current = match kind {
                        Output::Snapshot
                            if manifest["scopes"].as_array().is_some_and(|scopes| {
                                scopes.iter().any(|scope| scope.get("id").is_some())
                            }) =>
                        {
                            gosanja_schema::snapshot::COMPOSITE_SCHEMA_VERSION.to_string()
                        }
                        Output::Diff
                            if manifest["old"]["schema"] == "0.12"
                                || manifest["new"]["schema"] == "0.12" =>
                        {
                            gosanja_schema::diff::SCOPED_DIFF_VERSION.to_string()
                        }
                        _ => kind.schema().clone(),
                    };
                    assert_eq!(
                        manifest["schema"],
                        json!(current),
                        "{} is stamped with the current schema",
                        path.display()
                    );
                }
                continue;
            }
            // One validator per file: the public pair holds thousands of rows.
            let validator = schemas.validator(schema);
            for (number, line) in text.lines().enumerate() {
                let row: Value = serde_json::from_str(line)
                    .unwrap_or_else(|e| panic!("{}:{}: not JSON: {e}", path.display(), number + 1));
                let errors: Vec<String> = validator
                    .iter_errors(&row)
                    .map(|e| format!("{e} at {}", e.instance_path()))
                    .collect();
                assert!(
                    errors.is_empty(),
                    "{}:{}: {errors:?}",
                    path.display(),
                    number + 1
                );
            }
        }
    }
}

#[test]
fn frozen_fixtures_keep_their_layout_and_version() {
    use std::fmt::Write as _;

    use sha2::{Digest, Sha256};

    let root = repository().join("fixtures/diff-public");
    for (side, hashes) in [
        (
            "v0.20.0",
            [
                (
                    "entities.jsonl",
                    "d6c4f5fccc9c87e4f1dd564995f5ee8354826baf7bf3d78a253c6f18c1782806",
                ),
                (
                    "externals.jsonl",
                    "ab939dba9ab4039b59c22ff75c9bde253e058970d1cd12cf6dd4c125c9ba3c05",
                ),
                (
                    "files.jsonl",
                    "c18ed72e8b96435a76ab8dccc635b17289592d116c041f7dacc0e5cd630d80c8",
                ),
                (
                    "gaps.jsonl",
                    "dc8839208e98e005eb8c97bcd2a7652d58d90b1c0b8d29d849ec17884ec8ad37",
                ),
                (
                    "manifest.json",
                    "240574d115cbd02cf19850abe519d31556eb2abacffdf8be1ddd68d9f460538b",
                ),
                (
                    "relations.jsonl",
                    "05fcb7b4e68ae16905009df402b0e735e13db3db09af5a258796bd44704175c6",
                ),
                (
                    "syntax.jsonl",
                    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
                ),
            ],
        ),
        (
            "v0.21.0",
            [
                (
                    "entities.jsonl",
                    "8ce8722e0334a24b7271729cd38a0484018d40cc072d138fc4625fdf868fad34",
                ),
                (
                    "externals.jsonl",
                    "03f2795f3d3664fb39a4f3caf2e03f860998291f7ef91659c96483b4c66abc0d",
                ),
                (
                    "files.jsonl",
                    "6c3a281e3ff778db0925a92632cab103b85c00ebe508bfb6282a9f9b1b6c46bc",
                ),
                (
                    "gaps.jsonl",
                    "dc8839208e98e005eb8c97bcd2a7652d58d90b1c0b8d29d849ec17884ec8ad37",
                ),
                (
                    "manifest.json",
                    "0f945c95fa826e46d769225f237e02c6cd4d3f6227085a6095272627fb83e5d1",
                ),
                (
                    "relations.jsonl",
                    "952465b91e63fcab972ba1f9857ae5dc568429f823144da259adaa246776f561",
                ),
                (
                    "syntax.jsonl",
                    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
                ),
            ],
        ),
    ] {
        let directory = root.join(side);
        let actual: BTreeMap<_, _> = fs::read_dir(&directory)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                let name = entry.file_name().into_string().unwrap();
                let bytes = fs::read(entry.path()).unwrap();
                let mut sha256 = String::with_capacity(64);
                for byte in Sha256::digest(bytes) {
                    write!(sha256, "{byte:02x}").unwrap();
                }
                (name, sha256)
            })
            .collect();
        let expected: BTreeMap<_, _> = hashes
            .into_iter()
            .map(|(file, sha256)| (file.to_owned(), sha256.to_owned()))
            .collect();
        assert_eq!(actual, expected, "frozen fixture {side}");

        let manifest: Value =
            serde_json::from_slice(&fs::read(directory.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(manifest["schema"], "0.2");
    }
}

#[test]
fn the_diff_golden_is_the_specification_example() {
    let root = repository();
    for (name, _) in Output::Diff.files() {
        let example = fs::read(root.join("spec/examples/diff-basic").join(name))
            .unwrap_or_else(|e| panic!("spec/examples/diff-basic/{name}: {e}"));
        let golden = fs::read(root.join("fixtures/diff-basic/expected").join(name))
            .unwrap_or_else(|e| panic!("fixtures/diff-basic/expected/{name}: {e}"));
        assert!(
            example == golden,
            "{name}: the golden differs from the example"
        );
    }
}

/// A changed row needs properties, each side of a property is a value, and a removed or rekeyed row carries none.
#[test]
fn diff_entity_rows_the_specification_forbids_fail() {
    let schemas = Schemas::load();
    for (schema, row) in [
        (
            "diff-entity",
            json!({"change": "changed", "old": "cargo:d:a().", "new": "cargo:d:a()."}),
        ),
        (
            "diff-entity",
            json!({"change": "moved", "old": "cargo:d:a().", "new": "cargo:d:b()."}),
        ),
        (
            "diff-entity",
            json!({"change": "removed", "old": "cargo:d:a().", "name": "a", "properties": {"lines": {"old": 1, "new": 2}}}),
        ),
        (
            "diff-entity",
            json!({"change": "added", "old": "cargo:d:a().", "new": "cargo:d:a().", "name": "a"}),
        ),
        (
            "diff-entity",
            json!({"change": "rekeyed", "old": "cargo:d:a().", "new": "cargo:d:a().~1", "properties": {"lines": {"old": 1, "new": 2}}}),
        ),
        (
            "diff-entity",
            json!({"change": "changed", "old": "cargo:d:a().", "new": "cargo:d:a().", "properties": {}}),
        ),
        (
            "diff-entity",
            json!({"change": "changed", "old": "cargo:d:a().", "new": "cargo:d:a().", "properties": {"lines": {}}}),
        ),
        (
            "diff-entity",
            json!({"change": "changed", "old": "cargo:d:a().", "new": "cargo:d:a().", "name": "a", "properties": {"lines": {"old": 1, "new": 2}}}),
        ),
        (
            "diff-entity",
            json!({"change": "changed", "old": "cargo:d:a().", "new": "cargo:d:a().", "properties": {"outline": {"old": {"call": 0}, "new": {}}}}),
        ),
    ] {
        schemas.assert_invalid(schema, &row);
    }
}

/// An external is never changed and never has properties.
#[test]
fn diff_external_rows_the_specification_forbids_fail() {
    let schemas = Schemas::load();
    for (schema, row) in [
        (
            "diff-external",
            json!({"change": "added", "new": "cargo:d:x().", "package": "cargo:d", "properties": {}}),
        ),
        (
            "diff-external",
            json!({"change": "changed", "old": "cargo:d:x().", "new": "cargo:d:x()."}),
        ),
        (
            "diff-external",
            json!({"change": "added", "new": "cargo:d:x()."}),
        ),
    ] {
        schemas.assert_invalid(schema, &row);
    }
}

/// A row carries its discriminators, and `endpoint` agrees with which ends are single.
#[test]
fn diff_relation_rows_the_specification_forbids_fail() {
    let schemas = Schemas::load();
    for (schema, row) in [
        (
            "diff-relation",
            json!({"change": "added", "from": {"new": "cargo:d:a()."}, "to": {"old": "cargo:d:b().", "new": "cargo:d:b()."}, "endpoint": "from", "rel": "ref"}),
        ),
        (
            "diff-relation",
            json!({"change": "added", "from": {"old": "cargo:d:a().", "new": "cargo:d:a()."}, "to": {"old": "cargo:d:b().", "new": "cargo:d:b()."}, "rel": "call", "resolution": "declared", "src": "adapter:x/syntax"}),
        ),
        (
            "diff-relation",
            json!({"change": "added", "from": {"old": "cargo:d:a().", "new": "cargo:d:a()."}, "to": {"old": "cargo:d:b().", "new": "cargo:d:b()."}, "rel": "call", "mechanism": "unknown", "src": "adapter:x/syntax"}),
        ),
        (
            "diff-relation",
            json!({"change": "added", "from": {"old": "cargo:d:a().", "new": "cargo:d:a()."}, "to": {"old": "cargo:d:b().", "new": "cargo:d:b()."}, "rel": "call", "mechanism": "unknown", "resolution": "declared"}),
        ),
        (
            "diff-relation",
            json!({"change": "added", "from": {"new": "cargo:d:a()."}, "to": {"old": "cargo:d:b().", "new": "cargo:d:b()."}, "rel": "ref", "roles": []}),
        ),
        (
            "diff-relation",
            json!({"change": "added", "from": {"old": "cargo:d:a().", "new": "cargo:d:a()."}, "to": {"old": "cargo:d:b().", "new": "cargo:d:b()."}, "endpoint": "both", "rel": "ref", "roles": []}),
        ),
        (
            "diff-relation",
            json!({"change": "added", "from": {"new": "cargo:d:a()."}, "to": {"old": "cargo:d:b().", "new": "cargo:d:b()."}, "endpoint": "to", "rel": "ref", "roles": []}),
        ),
        (
            "diff-relation",
            json!({"change": "added", "from": {"old": "cargo:d:a()."}, "to": {"old": "cargo:d:b().", "new": "cargo:d:b()."}, "endpoint": "from", "rel": "ref", "roles": []}),
        ),
        (
            "diff-relation",
            json!({"change": "removed", "from": {"new": "cargo:d:a()."}, "to": {"old": "cargo:d:b().", "new": "cargo:d:b()."}, "endpoint": "from", "rel": "ref", "roles": []}),
        ),
        (
            "diff-relation",
            json!({"change": "added", "from": {"old": "cargo:d:a().", "new": "cargo:d:a()."}, "to": {"old": "cargo:d:b().", "new": "cargo:d:b()."}, "rel": "ref", "roles": [], "src": "core:reference-in-body"}),
        ),
        (
            "diff-relation",
            json!({"change": "added", "from": {"old": "cargo:d:a().", "new": "cargo:d:a()."}, "to": {"old": "cargo:d:b().", "new": "cargo:d:b()."}, "rel": "call", "mechanism": "unknown", "resolution": "direct", "src": "adapter:x/syntax"}),
        ),
        (
            "diff-relation",
            json!({"change": "added", "from": {"old": "cargo:d:a().", "new": "cargo:d:a()."}, "to": {"old": "cargo:d:b().", "new": "cargo:d:b()."}, "rel": "call", "mechanism": "static", "resolution": "declared", "src": "adapter:x/calls"}),
        ),
    ] {
        schemas.assert_invalid(schema, &row);
    }
}

/// A measure is at most 1 000 000, every feature is present, a rank is 1 to 3; a snapshot manifest is not a diff manifest.
#[test]
fn diff_candidate_and_manifest_rows_the_specification_forbids_fail() {
    let schemas = Schemas::load();
    for (schema, row) in [
        (
            "diff-candidate",
            json!({"old": "cargo:d:a().", "new": "cargo:d:b().", "rank": 1, "score": 1_000_001, "name": 0, "file": 0, "parents": 0, "size": 0, "outgoing": 0, "incoming": 0}),
        ),
        (
            "diff-candidate",
            json!({"old": "cargo:d:a().", "new": "cargo:d:b().", "rank": 1, "score": 500_000, "name": 0, "file": 0, "parents": 0, "size": 0, "outgoing": 0}),
        ),
        (
            "diff-candidate",
            json!({"old": "cargo:d:a().", "new": "cargo:d:b().", "rank": 4, "score": 500_000, "name": 0, "file": 0, "parents": 0, "size": 0, "outgoing": 0, "incoming": 0}),
        ),
        ("diff-manifest", json!({"format": "gosanja-snapshot"})),
    ] {
        schemas.assert_invalid(schema, &row);
    }
}

/// The first paragraph after a Markdown document's title, its lines joined by spaces.
fn opening(path: &str) -> String {
    let text = fs::read_to_string(repository().join(path))
        .unwrap_or_else(|e| panic!("{path} must exist: {e}"));
    let mut lines = text
        .lines()
        .skip_while(|l| l.starts_with('#') || l.is_empty());
    let mut paragraph = Vec::new();
    for line in lines.by_ref() {
        if line.is_empty() {
            break;
        }
        paragraph.push(line.trim());
    }
    paragraph.join(" ")
}

/// Both documents of the diff begin with what a row says and what it does not, before the
/// command or the files, so that no reader meets a row first.
#[test]
fn both_diff_documents_open_with_what_a_row_states() {
    for path in ["spec/diff.md", "docs/diff.md"] {
        let first = opening(path);
        for phrase in [
            "one snapshot holds a statement and the other does not",
            "never says that the code changed",
            "gap counts per kind",
        ] {
            assert!(
                first.contains(phrase),
                "{path} opens without \"{phrase}\": {first}"
            );
        }
    }
}

/// An added or removed row carries what its snapshot row has by its variant, and a property
/// that is compared only when both sides observed it has both sides.
#[test]
fn diff_entity_rows_carry_what_their_variant_and_property_require() {
    let schemas = Schemas::load();
    for row in [
        json!({"change": "added", "new": "cargo:d:f().", "name": "f", "file": "src/lib.rs"}),
        json!({"change": "removed", "old": "cargo:d:f().~1", "name": "f", "role": "callable", "member_of": "cargo:d:f()."}),
        json!({"change": "added", "new": "cargo:d:m/", "name": "m", "virtual": true}),
        json!({"change": "changed", "old": "cargo:d:m/", "new": "cargo:d:m/", "properties": {"file": {"new": "src/lib.rs"}}}),
        json!({"change": "changed", "old": "cargo:d:f().", "new": "cargo:d:f().", "properties": {"lines": {"old": 2}}}),
        json!({"change": "changed", "old": "cargo:d:f().", "new": "cargo:d:f().", "properties": {"outline": {"new": {}}}}),
        json!({"change": "changed", "old": "cargo:d:f().", "new": "cargo:d:f().", "properties": {"kind": {"note": "x"}}}),
    ] {
        schemas.assert_invalid("diff-entity", &row);
    }
    for row in [
        json!({"change": "removed", "old": "cargo:d:f().", "name": "f", "role": "callable"}),
        json!({"change": "added", "new": "cargo:d:m/", "name": "m", "role": "container"}),
        json!({"change": "added", "new": "cargo:d:g().", "name": "g", "group": true}),
        json!({"change": "added", "new": "cargo:d:m/", "name": "m", "role": "container", "virtual": true}),
        json!({"change": "removed", "old": "cargo:d:f().~1", "name": "f", "role": "callable", "member_of": "cargo:d:f().", "file": "src/a.rs"}),
        json!({"change": "changed", "old": "cargo:d:f().", "new": "cargo:d:f().", "properties": {"visibility": {"new": "pub"}}}),
        json!({"change": "changed", "old": "cargo:d:f().", "new": "cargo:d:f().", "properties": {"lines": {"old": 2, "new": 3}, "later": 1}}),
        json!({"change": "added", "new": "cargo:d:f().", "name": "f", "role": "callable", "file": "src/lib.rs", "later": true}),
    ] {
        schemas.assert_valid("diff-entity", &row);
    }
}
