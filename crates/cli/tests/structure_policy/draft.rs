//! `structure draft` writes a first policy from what a snapshot shows.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

use super::support::{
    assert_status, check, gosanja, mark, path_text, read_rows, reference, snapshot,
    update_manifest, write_rows,
};

fn expected(fixture: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(fixture)
        .join("expected")
}

fn draft(root: &Path, snapshot: &Path, opened: &[&str]) -> String {
    let (text, told) = draft_and_tell(root, snapshot, opened);
    assert_eq!(told, "");
    text
}

fn draft_and_tell(root: &Path, snapshot: &Path, opened: &[&str]) -> (String, String) {
    let args = [&["structure", "draft", path_text(snapshot)], opened].concat();
    let output = gosanja(root, &args);
    assert_status(&output, 0);
    let told = String::from_utf8(output.stderr).expect("UTF-8 message");
    let text = String::from_utf8(output.stdout).expect("UTF-8 policy");
    fs::write(root.join("gosanja.toml"), &text).expect("policy");
    (text, told)
}

/// The part that a reader edits, without the lines about the snapshot.
fn body(text: &str) -> &str {
    &text[text.find("format-version").expect("policy")..]
}

#[test]
fn a_drafted_policy_allows_what_the_snapshot_shows() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = expected("ts-flow");
    let text = draft(root, &current, &["src"]);
    assert!(text.starts_with("# Drafted by gosanja "), "{text}");
    assert!(text.contains("from snapshot sha256:"), "{text}");
    assert_eq!(
        body(&text),
        r#"format-version = 1

[scope]
include = ["."]

[[module]]
name = "Badge"
paths = ["src/Badge.svelte"]

[[module]]
name = "commonjs"
paths = ["src/commonjs.cjs"]

[[module]]
name = "flow"
paths = ["src/flow.ts"]

[[module]]
name = "legacy"
paths = ["src/legacy.js"]

[[module]]
name = "packages"
paths = ["packages/"]

[[module]]
name = "shapes"
paths = ["src/shapes.ts"]

[[module]]
name = "view"
paths = ["src/view.tsx"]

[[module]]
name = "widget"
paths = ["src/widget.jsx"]

[[rule]]
name = "directions"
kind = "allowed-dependencies"
group-by = "module"
exclude-tests = true
allowed = [
  { from = "flow", to = "legacy" }, # 3 references
  { from = "flow", to = "packages" }, # 11 references
  { from = "flow", to = "shapes" }, # 14 references
  { from = "view", to = "flow" }, # 4 references
  { from = "widget", to = "view" }, # 4 references
]
"#
    );
    assert!(!text.contains("not cut"), "{text}");
    check(root, &current, None, 0);
    let without = text.replace("  { from = \"view\", to = \"flow\" }, # 4 references\n", "");
    fs::write(root.join("gosanja.toml"), without).expect("policy");
    let report = check(root, &current, None, 1);
    assert_eq!(report["rules"][0]["violations"][0]["from"], "view");
}

#[test]
fn a_drafted_policy_passes_for_each_language() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    for (fixture, opened, modules) in [
        ("go-flow", &[][..], &["root", "meter"][..]),
        ("rust-targets", &["src/"], &["a", "bin", "indep", "shared"]),
        ("multi-language", &[], &["nested", "src"]),
    ] {
        let current = expected(fixture);
        let text = draft(root, &current, opened);
        for module in modules {
            assert!(
                text.contains(&format!("name = \"{module}\"\n")),
                "{module}: {text}"
            );
        }
        check(root, &current, None, 0);
    }
}

#[test]
fn a_name_on_the_path_to_a_rust_item_makes_no_direction_inside_a_crate() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [
        ("item", "src/item.rs"),
        ("lib", "src/lib.rs"),
        ("user", "src/user.rs"),
    ];
    let relations = [
        reference("item", "lib", "src/item.rs", &[1]),
        reference("lib", "item", "src/lib.rs", &[1]),
        reference("user", "lib", "src/user.rs", &[1]),
    ];
    // Each target is a crate.
    let map = |name: &str, relations: &[Value], targets: [&[&str]; 3]| {
        let map = snapshot(root, name, &files, relations.to_vec(), &[]);
        mark(&map, &[], &[]);
        let mut rows = read_rows(&map, "files");
        for (row, targets) in rows.iter_mut().zip(targets) {
            row["targets"] = json!(targets);
        }
        write_rows(&map, "files", &rows);
        let all: BTreeSet<_> = targets.concat().into_iter().collect();
        let row = read_rows(&map, "targets").remove(0);
        let rows: Vec<_> = all
            .iter()
            .map(|target| {
                let mut row = row.clone();
                row["key"] = json!(target);
                row
            })
            .collect();
        write_rows(&map, "targets", &rows);
        update_manifest(&map, |manifest| {
            manifest["counts"]["targets"] = json!(rows.len());
        });
        let mut entities = read_rows(&map, "entities");
        entities[1]["kind"] = json!("rust:module");
        write_rows(&map, "entities", &entities);
        assert_status(&gosanja(root, &["validate", name]), 0);
        map
    };

    // Three crates. The use of a crate is a dependency, whatever names it.
    let text = draft(
        root,
        &map("crates", &relations, [&["a"], &["b"], &["c"]]),
        &["src"],
    );
    assert!(text.contains("in a circle: item, lib."), "{text}");
    assert!(text.contains("{ from = \"item\", to = \"lib\" }"), "{text}");
    assert!(!text.contains("exclude-target-kinds"), "{text}");

    // The file of `item` belongs to two crates, and one of them is that of `lib`.
    let targets: [&[&str]; 3] = [&["a", "b"], &["b"], &["c"]];
    let current = map("parts", &relations, targets);
    let text = draft(root, &current, &["src"]);
    assert!(
        text.ends_with(
            "\n[[rule]]\nname = \"directions\"\nkind = \"allowed-dependencies\"\n\
             group-by = \"module\"\nexclude-tests = true\n\
             # The names on the path to an item make no direction. The item itself does. \
             The check does not see\n\
             # `use order::*` or the use of a module that only re-exports the item.\n\
             exclude-target-kinds = [\"rust:module\"]\n\
             # Nor does it see these directions between crates, which only such names show:\n\
             # user -> lib.\n\
             allowed = [\n  { from = \"lib\", to = \"item\" }, # 1 reference\n]\n"
        ),
        "{text}"
    );
    check(root, &current, None, 0);

    // A definition is used in each direction inside the crate, so nothing is left out.
    let [to_root, back, between] = relations;
    let of_item = reference("item", "user", "src/item.rs", &[1]);
    let current = map("used", &[to_root, of_item, back, between], targets);
    let mut entities = read_rows(&current, "entities");
    entities[2]["def"] = json!({"file":"src/lib.rs", "name":[2, 0, 2, 1], "body":[2, 0, 3, 0],
                                "body_src":"scip:fixture"});
    write_rows(&current, "entities", &entities);
    let text = draft(root, &current, &["src"]);
    assert!(
        text.contains("{ from = \"item\", to = \"lib\" }, # 2 references"),
        "{text}"
    );
    assert!(!text.contains("exclude-target-kinds"), "{text}");
}

#[test]
fn a_draft_says_what_it_does_not_see() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let text = draft(root, &expected("go-flow"), &[]);
    assert!(
        text.contains(
            "\
# The snapshot is of this build: linux-amd64.
# Left out for other builds, tests included: 3 files. The check does not see a direction
# that only they have.
selected-builds-only = true
"
        ),
        "{text}"
    );
    let text = draft(root, &expected("rust-targets"), &["src"]);
    assert!(
        text.contains(
            "\
# examples/ has 2 of the 14 files and is not cut into modules. This cuts it:
#   gosanja structure draft SNAPSHOT examples src
"
        ),
        "{text}"
    );
    assert!(!text.contains("builds"), "{text}");
}

#[test]
fn the_command_for_a_finer_cut_can_be_copied() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    for (index, directory) in ["--lib", "$HOME", "it's `a` \"b\"", "자료", "=x*"]
        .into_iter()
        .enumerate()
    {
        let files = ["one", "two", "three"].map(|name| format!("{directory}/{name}.rs"));
        let current = snapshot(
            root,
            &format!("current-{index}"),
            &[
                ("a", &files[0]),
                ("b", &files[1]),
                ("c", &files[2]),
                ("d", "app/four.rs"),
                ("e", "app/five.rs"),
                ("f", "main.rs"),
            ],
            vec![],
            &[],
        );
        mark(&current, &[], &[]);
        let text = draft(root, &current, &[]);
        let command = text
            .lines()
            .find_map(|line| line.strip_prefix("#   gosanja structure draft SNAPSHOT "));
        let command = command.unwrap_or_else(|| panic!("{directory}: {text}"));
        let output = Command::new("sh")
            .args(["-c", &format!("\"$0\" structure draft \"$1\" {command}")])
            .args([env!("CARGO_BIN_EXE_gosanja"), path_text(&current)])
            .env("HOME", root)
            .current_dir(root)
            .output()
            .expect("run the shell");
        assert_status(&output, 0);
        let cut = String::from_utf8_lossy(&output.stdout);
        assert!(cut.contains("name = \"three\"\n"), "{directory}: {cut}");
    }
}

#[test]
fn a_directory_that_cannot_be_typed_is_named_without_a_command() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [
        ("a", "x\ny/deep/one.rs"),
        ("b", "x\ny/deep/two.rs"),
        ("c", "x\ny/three.rs"),
        ("d", "x\ny/four.rs"),
    ];
    let current = snapshot(root, "current", &files, vec![], &[]);
    mark(&current, &[], &[]);
    let text = draft(root, &current, &[]);
    assert!(
        text.contains(
            "# \"x\\ny/deep/\" has 2 of the 4 files and is not cut into modules.\nformat"
        ),
        "{text}"
    );
}

#[test]
fn a_project_of_one_module_has_no_directions() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = snapshot(root, "current", &[("a", "src/a.rs")], vec![], &[]);
    mark(&current, &[], &[]);
    let text = draft(root, &current, &[]);
    assert!(
        text.contains("name = \"a\"\npaths = [\"src/a.rs\"]\n"),
        "{text}"
    );
    assert!(text.ends_with("allowed = [\n]\n"), "{text}");
    check(root, &current, None, 0);
}

#[test]
fn files_and_directories_of_one_name_are_one_module() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = snapshot(
        root,
        "current",
        &[
            ("a", "src/router.rs"),
            ("b", "src/router/trie.rs"),
            ("c", "src/store.rs"),
            ("d", "src/util/store/disk.rs"),
            ("e", "src/util/text.rs"),
        ],
        vec![
            reference("a", "b", "src/router.rs", &[1]),
            reference("a", "c", "src/router.rs", &[2, 3]),
            reference("c", "b", "src/store.rs", &[2]),
            reference("d", "c", "src/util/store/disk.rs", &[2]),
        ],
        &[],
    );
    mark(&current, &[], &[]);
    let text = draft(root, &current, &["src/util/", "src"]);
    for part in [
        "name = \"router\"\npaths = [\"src/router.rs\", \"src/router/\"]\n",
        // Two modules would be called store.
        "name = \"src/store\"\npaths = [\"src/store.rs\"]\n",
        "name = \"src/util/store\"\npaths = [\"src/util/store/\"]\n",
        "name = \"text\"\npaths = [\"src/util/text.rs\"]\n",
        "# These 2 modules depend on each other in a circle: router, src/store.\n",
        "{ from = \"router\", to = \"src/store\" }, # 2 references, 1 the other way\n",
        "{ from = \"src/store\", to = \"router\" }, # 1 reference, 2 the other way\n",
        "{ from = \"src/util/store\", to = \"src/store\" }, # 1 reference\n",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

#[test]
fn a_package_is_one_module_beside_a_directory_of_its_name() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = expected("go-flow");
    let moved = root.join("moved");
    fs::create_dir(&moved).expect("snapshot directory");
    for entry in fs::read_dir(&current).expect("fixture") {
        let entry = entry.expect("table");
        let text = fs::read_to_string(entry.path()).expect("text");
        let text = text.replace("\"meter/meter.go\"", "\"root/meter.go\"");
        fs::write(moved.join(entry.file_name()), text).expect("table");
    }
    let mut files = read_rows(&moved, "files");
    files.sort_by_key(|row| row["path"].as_str().map(str::to_owned));
    write_rows(&moved, "files", &files);
    let text = draft(root, &moved, &[]);
    assert!(
        text.contains("name = \".\"\npaths = [\"flow.go\", \"tagged.go\", \"zz_generated.go\"]\n")
    );
    assert!(
        text.contains("name = \"root\"\npaths = [\"root/\"]\n"),
        "{text}"
    );
}

#[test]
fn a_direction_that_may_be_a_test_is_left_to_the_reader() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [("a", "src/a.rs"), ("b", "src/b.rs"), ("c", "src/c.rs")];
    let relations = vec![
        reference("a", "b", "src/a.rs", &[1]),
        reference("c", "b", "src/c.rs", &[1]),
    ];
    let current = snapshot(root, "current", &files, relations, &[]);
    let gap = json!({"gap":"skipped-file", "file":"src/c.rs", "layer":"syntax",
                     "code":"test-rows-incomplete", "src":"adapter:fixture/syntax"});
    mark(&current, &[], &[gap]);
    let (text, told) = draft_and_tell(root, &current, &[]);
    assert!(text.contains("{ from = \"a\", to = \"b\" }, # 1 reference\n"));
    assert!(!text.contains("from = \"c\""), "{text}");
    assert_eq!(
        told,
        "gosanja: this snapshot cannot settle every direction between the modules. `gosanja structure check` says why.\n"
    );
    check(root, &current, None, 4);
}

#[test]
fn a_draft_of_one_module_says_when_the_check_cannot_judge_it() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = snapshot(root, "current", &[("a", "a.rs")], vec![], &[]);
    let gap = json!({"gap":"document-outside-root", "layer":"base", "count":1, "src":"scip:test"});
    mark(&current, &[], &[gap]);
    let (_, told) = draft_and_tell(root, &current, &[]);
    assert!(told.contains("cannot settle"), "{told}");
    check(root, &current, None, 4);
}

#[test]
fn a_path_that_no_module_can_be_called_after_is_refused() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [("a", "a.rs"), ("b", "b\tc.rs")];
    let current = snapshot(root, "current", &files, vec![], &[]);
    mark(&current, &[], &[]);
    let output = gosanja(root, &["structure", "draft", path_text(&current)]);
    assert_status(&output, 2);
    assert_eq!(output.stdout, b"");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "gosanja: a module cannot be called \"b\\tc\", as a path of the snapshot is\n"
    );
}

#[test]
fn whole_files_and_parts_of_other_builds_are_told_apart() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [("a", "a.rs"), ("b", "b.rs"), ("c", "c.rs")];
    let current = snapshot(root, "current", &files, vec![], &[]);
    let gap = |file: &str| {
        json!({"gap":"skipped-file", "file":file, "layer":"base",
               "code":"build-constraint", "src":"adapter:fixture/base"})
    };
    let mut part = gap("a.rs");
    part["range"] = json!([1, 0, 1, 1]);
    mark(&current, &[], &[part, gap("d.rs")]);
    let text = draft(root, &current, &[]);
    assert!(
        text.contains("tests included: 1 file and parts of 1 more."),
        "{text}"
    );
}

#[test]
fn a_file_that_only_calls_name_is_no_module() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = snapshot(root, "current", &[("a", "a.rs")], vec![], &[]);
    mark(&current, &[], &[]);
    let mut files = read_rows(&current, "files");
    let mut named = files[0].clone();
    named["path"] = "gen.rs".into();
    let row = named.as_object_mut().expect("a row");
    row.remove("language");
    files.push(named);
    write_rows(&current, "files", &files);
    update_manifest(&current, |manifest| {
        manifest["counts"]["files"] = files.len().into();
    });
    let text = draft(root, &current, &[]);
    assert!(!text.contains("gen.rs"), "{text}");
}

#[test]
fn the_directory_with_most_of_the_code_is_opened() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = snapshot(
        root,
        "current",
        &[
            ("a", "app/core/one/a.rs"),
            ("b", "app/core/two/b.rs"),
            ("c", "app/core/two/c.rs"),
            ("d", "app/web/d.rs"),
            ("e", "tool/e.rs"),
            ("f", "tool/f.rs"),
        ],
        vec![],
        &[],
    );
    mark(&current, &[], &[]);
    let text = draft(root, &current, &[]);
    let modules: Vec<_> = text
        .lines()
        .filter(|line| line.starts_with("paths"))
        .collect();
    // `app/` has 4 of the 6 files, and `app/core/` with 3 not more than half.
    assert_eq!(
        modules,
        [
            "paths = [\"app/core/\"]",
            "paths = [\"tool/\"]",
            "paths = [\"app/web/\"]"
        ]
    );
}

#[test]
fn only_production_code_makes_modules() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = snapshot(
        root,
        "current",
        &[("a", "src/a.rs"), ("b", "src/b.rs"), ("t", "tests/t.rs")],
        vec![],
        &[],
    );
    let bare = gosanja(root, &["structure", "draft", path_text(&current)]);
    assert_status(&bare, 2);
    let error = String::from_utf8_lossy(&bare.stderr);
    assert!(
        error.contains("the syntax layer of . is missing, which says what is test code"),
        "{error}"
    );
    mark(&current, &["tests/t.rs"], &[]);
    let text = draft(root, &current, &[]);
    assert!(!text.contains("tests/"), "{text}");
    for (opened, message) in [
        ("docs", "no production code of the snapshot is in docs"),
        (
            "src/a.rs",
            "no production code of the snapshot is in src/a.rs",
        ),
        ("tests", "no production code of the snapshot is in tests"),
    ] {
        let output = gosanja(root, &["structure", "draft", path_text(&current), opened]);
        assert_status(&output, 2);
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(message), "{error}");
        assert_eq!(output.stdout, b"");
    }
}
