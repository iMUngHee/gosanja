use gosanja_core::write::SnapshotFiles;

use crate::fixture::{appended, check, check_with_root, golden, with};

#[test]
fn a_gap_must_name_listed_files_and_existing_rows() {
    let gap = |row: &str| {
        let files = appended(golden(), "gaps.jsonl", &[row]);
        with(files, "manifest.json", |t| {
            t.replace(r#""gaps":0"#, r#""gaps":1"#)
        })
    };
    // A document gap may name a file that was never indexed; a gap with a range may not.
    let unindexed =
        gap(r#"{"gap":"source-unavailable","file":"src/other.rs","src":"scip:rust-analyzer"}"#);
    assert_eq!(check(&unindexed), []);
    let unlisted = gap(
        r#"{"gap":"open-call","file":"src/other.rs","range":[0,0,0,1],"layer":"syntax","src":"adapter:x/syntax"}"#,
    );
    assert_eq!(check(&unlisted), [("gaps.jsonl", "unknown-file")]);
    let dangling = gap(
        r#"{"gap":"symbol-collision","keys":["cargo:demo:x/","cargo:demo:x/~1","cargo:demo:x/~2"],"src":"core:identity"}"#,
    );
    assert_eq!(
        check(&dangling),
        [("gaps.jsonl", "dangling-key"); 3],
        "one per key"
    );
    let outside = gap(
        r#"{"gap":"open-call","file":"src/lib.rs","range":[9,0,9,1],"layer":"syntax","src":"adapter:x/syntax"}"#,
    );
    assert_eq!(check(&outside), [("gaps.jsonl", "position-outside-file")]);
}

#[test]
fn unresolved_module_gaps_name_nonempty_unique_sites() {
    let rows = |rows: &[&str]| {
        with(
            appended(golden(), "gaps.jsonl", rows),
            "manifest.json",
            |t| t.replace(r#""gaps":0"#, &format!(r#""gaps":{}"#, rows.len())),
        )
    };
    let valid = r#"{"gap":"unresolved-module","file":"src/lib.rs","range":[0,0,0,1],"layer":"base","src":"adapter:x/base"}"#;
    assert_eq!(check_with_root(&rows(&[valid])), []);
    assert_eq!(
        check(&rows(&[valid, valid])),
        [("gaps.jsonl", "duplicate-row")]
    );
    let empty = valid.replace("[0,0,0,1]", "[0,0,0,0]");
    assert_eq!(check(&rows(&[&empty])), [("gaps.jsonl", "empty-range")]);
    let wrong_layer = valid.replace("\"base\"", "\"syntax\"");
    assert!(check(&rows(&[&wrong_layer])).contains(&("gaps.jsonl", "schema")));
}

#[test]
fn a_skipped_file_gap_names_a_file_that_need_not_be_listed() {
    let gaps = |rows: &[&str]| {
        let files = appended(golden(), "gaps.jsonl", rows);
        let count = rows.len();
        with(files, "manifest.json", |t| {
            t.replace(r#""gaps":0"#, &format!(r#""gaps":{count}"#))
        })
    };
    let skipped = gaps(&[
        r#"{"gap":"skipped-file","file":"src/generated.rs","layer":"base","code":"parse-error","src":"adapter:x/base"}"#,
        r#"{"gap":"skipped-file","file":"src/generated.rs","layer":"syntax","code":"parse-error","src":"adapter:x/syntax"}"#,
        r#"{"gap":"skipped-file","file":"src/lib.rs","layer":"calls","code":"too-large","src":"adapter:x/calls"}"#,
    ]);
    assert_eq!(check(&skipped), []);
    assert_eq!(check_with_root(&skipped), []);
    for malformed in [
        r#"{"gap":"skipped-file","file":"src/lib.rs","range":[0,0,0,1],"layer":"base","code":"x","src":"adapter:x/base"}"#,
        r#"{"gap":"skipped-file","file":"src/lib.rs","layer":"syntax","code":"x","src":"adapter:x/base"}"#,
        r#"{"gap":"skipped-file","file":"src/lib.rs","layer":"base","src":"adapter:x/base"}"#,
        r#"{"gap":"open-call","file":"src/lib.rs","range":[0,0,0,1],"layer":"base","src":"adapter:x/base"}"#,
    ] {
        let found = check(&gaps(&[malformed]));
        let of_the_table: Vec<_> = found.iter().filter(|(f, _)| *f == "gaps.jsonl").collect();
        assert_eq!(of_the_table, [&("gaps.jsonl", "schema")], "{malformed}");
    }
}

/// The golden with its one scope replaced by `scopes` and `rows` as its gaps.
fn noted(scopes: &[&str], rows: &[&str]) -> SnapshotFiles {
    let files = appended(golden(), "gaps.jsonl", rows);
    with(files, "manifest.json", |t| {
        let (head, rest) = t.split_once(r#""scopes":["#).expect("scopes");
        let (_, tail) = rest.split_once(r#"],"counts""#).expect("counts");
        format!(r#"{head}"scopes":[{}],"counts"{tail}"#, scopes.join(","))
            .replace(r#""gaps":0"#, &format!(r#""gaps":{}"#, rows.len()))
    })
}

/// A scope entry made by adapter `name`, with the given states of base and syntax.
fn scope_of(path: &str, name: Option<&str>, base: &str, syntax: &str) -> String {
    let adapter = name.map_or_else(String::new, |name| {
        format!(r#""adapter":{{"name":"{name}","version":"1","contract":"0.8"}},"#)
    });
    format!(
        r#"{{"path":"{path}",{adapter}"indexers":[],"layers":{{"base":"{base}","syntax":"{syntax}","calls":"not-requested","build":"not-requested"}},"builds":[]}}"#
    )
}

fn diagnostic(scope: &str, layer: &str, code: &str) -> String {
    format!(
        r#"{{"gap":"layer-diagnostic","layer":"{layer}","scope":"{scope}","code":"{code}","src":"adapter:x/{layer}"}}"#
    )
}

fn of_gaps(files: &SnapshotFiles) -> Vec<&'static str> {
    check(files)
        .into_iter()
        .filter(|(file, _)| *file == "gaps.jsonl")
        .map(|(_, code)| code)
        .collect()
}

#[test]
fn a_layer_diagnostic_belongs_to_one_scope_of_its_adapter_with_the_layer_present() {
    let own = scope_of(".", Some("x"), "present", "present");
    let base = diagnostic(".", "base", "note");
    let syntax = diagnostic(".", "syntax", "note");
    assert_eq!(check(&noted(&[&own], &[&base, &syntax])), []);

    let elsewhere = diagnostic("other", "base", "note");
    assert_eq!(of_gaps(&noted(&[&own], &[&elsewhere])), ["unknown-scope"]);
    assert_eq!(
        of_gaps(&noted(&[&own, &own], &[&base])),
        ["ambiguous-scope"]
    );
    for stranger in [None, Some("y")] {
        let scope = scope_of(".", stranger, "present", "present");
        assert_eq!(
            of_gaps(&noted(&[&scope], &[&base])),
            ["diagnostic-of-another-adapter"],
            "{stranger:?}"
        );
    }
    for (layer, scope) in [
        ("base", scope_of(".", Some("x"), "failed", "present")),
        ("syntax", scope_of(".", Some("x"), "present", "failed")),
        ("syntax", scope_of(".", Some("x"), "present", "absent")),
        (
            "syntax",
            scope_of(".", Some("x"), "present", "not-requested"),
        ),
        ("calls", own.clone()),
        ("build", own.clone()),
    ] {
        let row = diagnostic(".", layer, "note");
        assert!(
            of_gaps(&noted(&[&scope], &[&row])).contains(&"diagnostic-outside-its-state"),
            "{layer} in {scope}"
        );
    }
}

#[test]
fn a_layer_diagnostic_is_one_row_for_each_scope_layer_and_code() {
    let dot = scope_of(".", Some("x"), "present", "present");
    let sub = scope_of("sub", Some("x"), "present", "not-requested");
    let base = diagnostic(".", "base", "note");
    assert_eq!(of_gaps(&noted(&[&dot], &[&base, &base])), ["duplicate-row"]);
    let other_code = diagnostic(".", "base", "other");
    let other_scope = diagnostic("sub", "base", "note");
    assert_eq!(
        of_gaps(&noted(&[&dot, &sub], &[&base, &other_code, &other_scope])),
        Vec::<&str>::new()
    );
    // The scope a row names decides the state it is held to.
    let here = diagnostic(".", "syntax", "note");
    let there = diagnostic("sub", "syntax", "note");
    assert_eq!(of_gaps(&noted(&[&dot, &sub], &[&here])), Vec::<&str>::new());
    assert_eq!(
        of_gaps(&noted(&[&dot, &sub], &[&there])),
        ["diagnostic-outside-its-state"]
    );
}
