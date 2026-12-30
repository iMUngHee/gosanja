//! The installed adapter under the engine on Windows, on `fixtures/rust-flow`, against the
//! snapshot made on Linux.
#![cfg(windows)]

use serde_json::Value;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn golden() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/rust-flow/expected")
}

/// The engine, built with the profile of the tests.
fn engine() -> PathBuf {
    let output = Command::new(env!("CARGO"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["build", "--locked", "--message-format=json"])
        .args(["-p", "gosanja", "--bin", "gosanja"])
        .args((!cfg!(debug_assertions)).then_some("--release"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find_map(|message| message["executable"].as_str().map(PathBuf::from))
        .unwrap()
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let to = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &to);
        } else {
            fs::copy(entry.path(), &to).unwrap();
        }
    }
}

/// The rows of a table without the member `withheld`, as text.
fn rows(snapshot: &Path, table: &str, withheld: Option<&str>) -> BTreeSet<String> {
    fs::read_to_string(snapshot.join(table))
        .unwrap()
        .lines()
        .map(|line| {
            let mut row: Value = serde_json::from_str(line).unwrap();
            if let Some(member) = withheld {
                row.as_object_mut().unwrap().remove(member);
            }
            row.to_string()
        })
        .collect()
}

#[test]
fn a_project_gives_the_golden_snapshot_but_for_the_facts_windows_withholds() {
    let temp = tempfile::tempdir().unwrap();
    // A space and letters outside ASCII, as the name of a user's directory can hold them.
    let top = temp.path().join("한 글");
    fs::create_dir(&top).unwrap();
    let root = top.join("rust-flow");
    copy_tree(golden().parent().unwrap(), &root);
    fs::remove_dir_all(root.join("expected")).unwrap();
    let out = top.join("snapshot");
    let engine = engine();
    let adapter = Path::new(env!("CARGO_BIN_EXE_gosanja-adapter-rust"));
    let run = |args: &[&str]| {
        let output = Command::new(&engine)
            .env("GOSANJA_ADAPTER_PATH", adapter.parent().unwrap())
            .args(args)
            .arg(&out)
            .arg("--root")
            .arg(&root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    run(&["index", "--without-sources", "--out"]);
    run(&["validate"]);

    for table in ["externals", "relations", "syntax", "targets"] {
        let table = format!("{table}.jsonl");
        assert_eq!(
            fs::read_to_string(out.join(&table)).unwrap(),
            fs::read_to_string(golden().join(&table)).unwrap(),
            "{table}"
        );
    }

    // Windows withholds which files a target compiles and which items are tests, and a gap
    // says so for each file.
    for (table, member) in [("files.jsonl", "targets"), ("entities.jsonl", "test")] {
        let found = rows(&out, table, None);
        assert_eq!(found, rows(&out, table, Some(member)), "{table}");
        assert_eq!(found, rows(&golden(), table, Some(member)), "{table}");
    }
    let gaps = rows(&out, "gaps.jsonl", None);
    let golden_gaps = rows(&golden(), "gaps.jsonl", None);
    assert!(golden_gaps.is_subset(&gaps), "{gaps:?}");
    let withheld: BTreeSet<(String, String)> = gaps
        .difference(&golden_gaps)
        .map(|gap| {
            let gap: Value = serde_json::from_str(gap).unwrap();
            let text = |member: &str| gap[member].as_str().unwrap().to_owned();
            (text("file"), text("code"))
        })
        .collect();
    let files = [
        "app/src/extra.rs",
        "app/src/main.rs",
        "kit/src/function_items.rs",
        "kit/src/lib.rs",
    ];
    let expected: BTreeSet<(String, String)> = files
        .into_iter()
        .flat_map(|file| {
            ["target-unknown", "test-rows-incomplete"].map(|code| (file.into(), code.into()))
        })
        .collect();
    assert_eq!(withheld, expected);
}
