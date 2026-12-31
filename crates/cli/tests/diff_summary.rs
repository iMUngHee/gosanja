//! `gosanja diff` without an output: what it tells a person, and that it writes nothing.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

fn fixture(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(path)
}

/// Runs in an empty directory with an empty environment and checks that it stays empty.
fn diff(args: &[&Path]) -> Output {
    let directory = tempfile::tempdir().expect("scratch");
    let output = Command::new(env!("CARGO_BIN_EXE_gosanja"))
        .arg("diff")
        .args(args)
        .current_dir(directory.path())
        .env_clear()
        .output()
        .expect("runs");
    let left = fs::read_dir(directory.path()).expect("readable").count();
    assert_eq!(left, 0, "a summary writes no file");
    output
}

fn summary(old: &Path, new: &Path) -> String {
    let output = diff(&[old, new]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert_eq!(stderr, "");
    String::from_utf8(output.stdout).expect("UTF-8")
}

/// The part of a summary from the line that starts with `title` to the next empty line.
fn section<'a>(summary: &'a str, title: &str) -> &'a str {
    let start = summary
        .find(&format!("\n{title}: "))
        .unwrap_or_else(|| panic!("no {title:?} in:\n{summary}"));
    summary[start + 1..]
        .split("\n\n")
        .next()
        .expect("a section")
}

/// A copy of the TypeScript fixture whose tables a case changes.
struct Edited(tempfile::TempDir);

impl Edited {
    fn new() -> Self {
        Self::of("ts-flow/expected")
    }

    fn of(snapshot: &str) -> Self {
        let directory = tempfile::tempdir().expect("scratch");
        for entry in fs::read_dir(fixture(snapshot)).expect("readable") {
            let entry = entry.expect("entry");
            if entry.path().is_file() {
                fs::copy(entry.path(), directory.path().join(entry.file_name())).expect("copy");
            }
        }
        Self(directory)
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    /// Rewrites a table and records its new row count.
    fn rows(self, table: &str, edit: impl FnOnce(&mut Vec<Value>)) -> Self {
        let path = self.path().join(format!("{table}.jsonl"));
        let mut rows: Vec<Value> = fs::read_to_string(&path)
            .expect("table")
            .lines()
            .map(|line| serde_json::from_str(line).expect("row"))
            .collect();
        let before = rows.clone();
        edit(&mut rows);
        assert_ne!(rows, before, "the edit of {table} changed nothing");
        let text = rows
            .iter()
            .fold(String::new(), |text, row| text + &row.to_string() + "\n");
        fs::write(path, text).expect("write");
        let manifest = self.path().join("manifest.json");
        let mut value: Value =
            serde_json::from_slice(&fs::read(&manifest).expect("manifest")).expect("JSON");
        value["counts"][table] = rows.len().into();
        fs::write(manifest, format!("{value}\n")).expect("write");
        self
    }

    fn build(self, context: Value) -> Self {
        let path = self.path().join("manifest.json");
        let mut manifest: Value =
            serde_json::from_slice(&fs::read(&path).expect("manifest")).expect("JSON");
        manifest["scopes"][0]["context"] = context;
        fs::write(path, format!("{manifest}\n")).expect("write");
        self
    }

    /// Drops the references that one file makes to another.
    fn without(self, from: &str, to: &str) -> Self {
        let [from, to] = [from, to].map(|file| format!("/`{file}`/"));
        self.rows("relations", |rows| {
            rows.retain(|row| {
                let names = |end: &str, file: &str| row[end].as_str().unwrap().contains(file);
                row["rel"] != "ref" || !names("from", &from) || !names("to", &to)
            });
        })
    }

    fn marked_as_test(self, path: &str) -> Self {
        self.rows("files", |rows| {
            let file = rows.iter_mut().find(|row| row["path"] == path);
            file.expect("the file")["test"] = "file".into();
        })
    }

    fn gap(self, gap: Value) -> Self {
        self.rows("gaps", |rows| {
            rows.push(gap);
            rows.sort_by_key(|row| {
                ["gap", "file"].map(|field| row[field].as_str().map(str::to_owned))
            });
        })
    }
}

fn unread(file: &str) -> Value {
    json!({ "gap": "source-unavailable", "file": file, "src": "scip:scip-typescript" })
}

fn unowned(file: &str, count: u64) -> Value {
    json!({
        "gap": "unattributed-references", "file": file, "count": count,
        "src": "core:reference-in-body"
    })
}

fn unresolved(file: &str) -> Value {
    json!({
        "gap": "unresolved-module", "file": file, "range": [0, 21, 0, 29], "layer": "base",
        "src": "adapter:typescript/base"
    })
}

/// Compares both ways round. Each time gives the summary, the name of the first snapshot in it,
/// and what the summary says happened to a dependency that the first snapshot lacks.
fn both_ways(first: &Path, second: &Path) -> [(String, &'static str, &'static str); 2] {
    [
        (summary(first, second), "old", "added"),
        (summary(second, first), "new", "removed"),
    ]
}

#[test]
fn a_summary_names_each_new_file_dependency_with_its_first_line() {
    assert_eq!(
        summary(
            &fixture("diff-basic/old/expected"),
            &fixture("diff-basic/new/expected")
        ),
        "files: 1 added, 0 removed
entities: 9 added, 4 removed, 6 changed
gaps: 4 -> 5 (skipped-file 2 -> 3)
not compared: build, calls

file dependencies added: 1
  src/lib.rs
    src/bin/extra.rs:2 (new file)

file dependencies removed: 0
"
    );
}

#[test]
fn swapping_the_snapshots_swaps_added_and_removed() {
    let text = summary(
        &fixture("diff-basic/new/expected"),
        &fixture("diff-basic/old/expected"),
    );
    assert_eq!(
        section(&text, "file dependencies added"),
        "file dependencies added: 0"
    );
    assert_eq!(
        section(&text, "file dependencies removed").trim_end(),
        "file dependencies removed: 1\n  src/lib.rs\n    src/bin/extra.rs:2 (removed file)"
    );
}

#[test]
fn dependencies_of_tests_are_told_apart() {
    let old = Edited::new()
        .without("flow.ts", "legacy.js")
        .without("require.spec.cts", "shapes.ts");
    let text = summary(old.path(), &fixture("ts-flow/expected"));
    assert_eq!(
        section(&text, "file dependencies added"),
        "file dependencies added: 1\n  src/legacy.js\n    src/flow.ts:4"
    );
    assert_eq!(
        section(&text, "file dependencies added, tests only"),
        "file dependencies added, tests only: 1\n  src/shapes.ts\n    src/require.spec.cts:1"
    );
}

#[test]
fn a_dependency_that_only_tests_had_counts_as_added() {
    let old = Edited::new().marked_as_test("src/view.tsx");
    let text = summary(old.path(), &fixture("ts-flow/expected"));
    assert_eq!(
        section(&text, "file dependencies added"),
        "file dependencies added: 1\n  src/flow.ts\n    src/view.tsx:1 (old snapshot: tests only)"
    );
}

#[test]
fn missing_facts_of_a_file_settle_nothing() {
    for (gap, reason) in [
        (unread("src/view.tsx"), "lacks facts of src/view.tsx"),
        (
            unowned("src/view.tsx", 1),
            "has more references without an owner here",
        ),
        (
            unresolved("src/view.tsx"),
            "has an import without a module here",
        ),
    ] {
        let partial = Edited::new()
            .without("view.tsx", "flow.ts")
            .without("flow.ts", "legacy.js")
            .gap(gap);
        for (text, name, verb) in both_ways(partial.path(), &fixture("ts-flow/expected")) {
            assert_eq!(
                section(&text, &format!("file dependencies possibly {verb}")).trim_end(),
                format!(
                    "file dependencies possibly {verb}: 1\n  src/flow.ts\n    \
                     src/view.tsx:1 ({name} snapshot {reason})"
                )
            );
            assert_eq!(
                section(&text, &format!("file dependencies {verb}")),
                format!("file dependencies {verb}: 1\n  src/legacy.js\n    src/flow.ts:4")
            );
        }
    }
}

#[test]
fn references_without_an_owner_on_both_sides_hold_nothing() {
    let whole = Edited::new().gap(unowned("src/view.tsx", 2));
    let partial = Edited::new()
        .without("view.tsx", "flow.ts")
        .gap(unowned("src/view.tsx", 2));
    for (text, _, verb) in both_ways(partial.path(), whole.path()) {
        assert_eq!(
            section(&text, &format!("file dependencies {verb}")).trim_end(),
            format!("file dependencies {verb}: 1\n  src/flow.ts\n    src/view.tsx:1")
        );
        assert!(!text.contains("possibly"), "{text}");
    }
}

#[test]
fn an_import_without_a_module_settles_nothing_even_when_both_sides_have_one() {
    let whole = Edited::new().gap(unresolved("src/view.tsx"));
    let partial = Edited::new()
        .without("view.tsx", "flow.ts")
        .gap(unresolved("src/view.tsx"));
    for (text, name, verb) in both_ways(partial.path(), whole.path()) {
        assert_eq!(
            section(&text, &format!("file dependencies possibly {verb}")).trim_end(),
            format!(
                "file dependencies possibly {verb}: 1\n  src/flow.ts\n    \
                 src/view.tsx:1 ({name} snapshot has an import without a module here)"
            )
        );
    }
}

#[test]
fn a_dropped_document_without_a_name_holds_no_file_that_was_read() {
    let gap =
        || json!({ "gap": "document-outside-root", "count": 1, "src": "scip:scip-typescript" });
    let whole = Edited::new().gap(gap());
    let partial = Edited::new().without("flow.ts", "legacy.js").gap(gap());
    for (text, _, verb) in both_ways(partial.path(), whole.path()) {
        assert_eq!(
            section(&text, &format!("file dependencies {verb}")).trim_end(),
            format!("file dependencies {verb}: 1\n  src/legacy.js\n    src/flow.ts:4")
        );
        assert!(!text.contains("possibly"), "{text}");
    }
}

#[test]
fn a_file_with_missing_facts_does_not_settle_that_only_tests_had_a_dependency() {
    for (gap, reason) in [
        (unread("src/view.tsx"), "lacks facts of src/view.tsx"),
        (
            unowned("src/view.tsx", 1),
            "has more references without an owner here",
        ),
    ] {
        let partial = Edited::new().marked_as_test("src/view.tsx").gap(gap);
        for (text, name, verb) in both_ways(partial.path(), &fixture("ts-flow/expected")) {
            assert_eq!(
                section(&text, &format!("file dependencies possibly {verb}")).trim_end(),
                format!(
                    "file dependencies possibly {verb}: 1\n  src/flow.ts\n    \
                     src/view.tsx:1 ({name} snapshot: tests only) \
                     ({name} snapshot {reason})"
                )
            );
            assert_eq!(
                section(&text, &format!("file dependencies {verb}")).trim_end(),
                format!("file dependencies {verb}: 0")
            );
        }
    }
}

#[test]
fn a_test_mark_that_one_snapshot_withholds_changes_no_dependency() {
    let marked = Edited::new().marked_as_test("src/view.tsx");
    let withheld = Edited::new().gap(json!({
        "gap": "skipped-file", "file": "src/view.tsx", "layer": "build", "code": "test-unknown",
        "src": "adapter:typescript/build"
    }));
    for ((text, name, verb), other) in both_ways(marked.path(), withheld.path())
        .into_iter()
        .zip(["new", "old"])
    {
        assert_eq!(
            section(&text, &format!("file dependencies possibly {verb}")).trim_end(),
            format!(
                "file dependencies possibly {verb}: 1\n  src/flow.ts\n    \
                 src/view.tsx:1 ({name} snapshot: tests only) \
                 ({other} snapshot lacks test marks of src/view.tsx)"
            )
        );
        assert_eq!(
            section(&text, &format!("file dependencies {verb}")).trim_end(),
            format!("file dependencies {verb}: 0")
        );
    }
}

#[test]
fn a_scope_that_one_snapshot_lacks_leaves_its_files_open() {
    let partial = summary(
        &fixture("multi-language/expected-partial"),
        &fixture("multi-language/expected"),
    );
    assert!(
        partial.starts_with("files: 0 added, 0 removed, 1 possibly added, 0 possibly removed\n"),
        "{partial}"
    );
    // One snapshot has a single scope and the other several, none of them the same.
    let other = summary(
        &fixture("ts-flow/expected"),
        &fixture("multi-language/expected"),
    );
    assert!(other.starts_with("files: 0 added, 0 removed, "), "{other}");
    assert_eq!(
        section(&other, "file dependencies removed").trim_end(),
        "file dependencies removed: 0"
    );
    assert!(
        section(&other, "file dependencies possibly removed")
            .starts_with("file dependencies possibly removed: 8\n"),
        "{other}"
    );
}

#[test]
fn snapshots_of_different_builds_are_said_to_be_such() {
    let unknown = fixture("ts-flow/expected");
    let linux = Edited::new().build(json!({ "target": "linux-amd64" }));
    let windows =
        Edited::new().build(json!({ "target": "windows-amd64", "features": ["debug", "fuse"] }));
    let line = "different builds: linux-amd64 -> windows-amd64 with debug,fuse; \
                what only one of them has is among the differences\n";
    assert!(summary(linux.path(), windows.path()).starts_with(line));
    for (old, new) in [
        (linux.path(), linux.path()),
        (unknown.as_path(), linux.path()),
        (windows.path(), unknown.as_path()),
    ] {
        assert!(summary(old, new).starts_with("files: 0 added"));
    }

    let scratch = tempfile::tempdir().expect("scratch");
    let output = Command::new(env!("CARGO_BIN_EXE_gosanja"))
        .arg("diff")
        .args([linux.path(), windows.path()])
        .arg("--out")
        .arg(scratch.path().join("diff"))
        .env_clear()
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stderr), line);
    let manifest = fs::read(scratch.path().join("diff/manifest.json")).expect("manifest");
    let manifest: Value = serde_json::from_slice(&manifest).expect("JSON");
    assert_eq!(
        manifest["old"]["context"],
        json!({ "target": "linux-amd64" })
    );
    assert_eq!(manifest["new"]["context"]["target"], "windows-amd64");
}

#[test]
fn different_builds_are_found_between_scopes_of_one_path_and_adapter() {
    let one = Edited::of("rust-flow/expected").build(json!({ "target": "linux-amd64" }));
    let several = Edited::of("multi-language/expected").build(json!({ "target": "windows-amd64" }));
    let same = Edited::of("multi-language/expected").build(json!({ "target": "linux-amd64" }));
    let line = |old: &str, new: &str| {
        format!(
            "different builds: rust@. {old} -> {new}; \
             what only one of them has is among the differences\n"
        )
    };
    let scratch = tempfile::tempdir().expect("scratch");
    for (old, new, expected) in [
        (&one, &several, line("linux-amd64", "windows-amd64")),
        (&several, &one, line("windows-amd64", "linux-amd64")),
        (&same, &several, line("linux-amd64", "windows-amd64")),
        (&one, &same, String::new()),
    ] {
        assert!(summary(old.path(), new.path()).starts_with(&expected));
        let bundle = scratch.path().join("diff.gj");
        let output = Command::new(env!("CARGO_BIN_EXE_gosanja"))
            .arg("diff")
            .args([old.path(), new.path()])
            .args(["--bundle", "--out"])
            .arg(&bundle)
            .env_clear()
            .output()
            .expect("runs");
        assert_eq!(String::from_utf8_lossy(&output.stderr), expected);
        assert_eq!(output.status.code(), Some(0));
        fs::remove_file(bundle).expect("a bundle");
    }
}

#[test]
fn an_input_that_cannot_be_compared_gives_no_summary() {
    let new = fixture("ts-flow/expected");
    let broken = Edited::new();
    fs::write(broken.path().join("relations.jsonl"), "{not json\n").expect("write");
    for (old, code) in [(broken.path(), 3), (Path::new("missing"), 3)] {
        let output = diff(&[old, &new]);
        assert_eq!(output.status.code(), Some(code));
        assert_eq!(output.stdout, b"");
        assert_ne!(output.stderr, b"");
    }
}
