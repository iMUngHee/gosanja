use gosanja_core::validate;

use crate::fixture::{appended, check, codes, golden, joined, with};

// manifest.json

#[test]
fn a_manifest_that_fails_its_schema_is_reported() {
    let files = with(golden(), "manifest.json", |t| {
        t.replace(r#""path":".""#, r#""path":"/abs""#)
    });
    assert_eq!(check(&files), [("manifest.json", "schema")]);
}

#[test]
fn counts_and_format_are_checked() {
    let files = with(golden(), "manifest.json", |t| {
        t.replace(r#""entities":13"#, r#""entities":12"#)
    });
    assert_eq!(check(&files), [("manifest.json", "count-mismatch")]);
}

#[test]
fn the_features_of_a_build_are_listed_once_and_in_order() {
    let context = |features: &str| {
        with(golden(), "manifest.json", |t| {
            t.replace(
                r#""path":".","#,
                &format!(
                    r#""path":".","context":{{"target":"linux-amd64","features":{features}}},"#
                ),
            )
        })
    };
    assert_eq!(check(&context(r#"["debug","fuse"]"#)), []);
    assert_eq!(
        check(&context(r#"["fuse","debug"]"#)),
        [("manifest.json", "unsorted-features")]
    );
    for refused in [r#"["fuse","fuse"]"#, r#"["a b"]"#, r#"["a,b"]"#] {
        assert_eq!(
            check(&context(refused)),
            [("manifest.json", "schema")],
            "{refused}"
        );
    }
}

// Missing and unreadable files.

#[test]
fn a_missing_table_is_reported_once_and_an_unreadable_one_only_as_unreadable() {
    let mut files = golden();
    files.syntax = None;
    files.gaps = None;
    files
        .unreadable
        .push(("gaps.jsonl", "a directory".to_owned()));
    assert_eq!(
        check(&files),
        [
            ("gaps.jsonl", "unreadable"),
            ("syntax.jsonl", "missing-file")
        ]
    );
}

#[cfg(unix)]
#[test]
fn reading_a_directory_tells_a_missing_table_from_an_unreadable_one() {
    let dir = tempfile::tempdir().expect("tempdir");
    for (name, bytes) in golden().named() {
        std::fs::write(dir.path().join(name), bytes.expect("golden file")).expect("write");
    }
    std::fs::remove_file(dir.path().join("syntax.jsonl")).expect("remove");
    std::fs::remove_file(dir.path().join("gaps.jsonl")).expect("remove");
    std::fs::create_dir(dir.path().join("gaps.jsonl")).expect("a directory in its place");
    let mut files = gosanja_core::write::SnapshotFiles::read(dir.path());
    let unreadable: Vec<_> = files.unreadable.iter().map(|(name, _)| *name).collect();
    assert_eq!(unreadable, ["gaps.jsonl"]);
    assert_eq!(
        check(&files),
        [
            ("gaps.jsonl", "unreadable"),
            ("syntax.jsonl", "missing-file")
        ]
    );

    std::fs::remove_dir(dir.path().join("gaps.jsonl")).expect("remove dir");
    std::fs::write(dir.path().join("gaps.jsonl"), "").expect("write");
    std::fs::write(dir.path().join("syntax.jsonl"), "").expect("write");
    files.read_tables(dir.path());
    assert_eq!(
        files.unreadable,
        [],
        "a reread replaces the table diagnostics"
    );
    assert_eq!(check(&files), []);
}

// Order and uniqueness.

#[test]
fn rows_out_of_order_and_repeated_keys_are_reported() {
    let swapped = with(golden(), "entities.jsonl", |t| {
        let mut lines: Vec<&str> = t.lines().collect();
        lines.swap(0, 1);
        joined(&lines)
    });
    assert_eq!(check(&swapped), [("entities.jsonl", "unsorted")]);

    let repeated = with(golden(), "externals.jsonl", |t| {
        let first = t.lines().next().expect("a row");
        format!("{first}\n{t}")
    });
    assert!(check(&repeated).contains(&("externals.jsonl", "duplicate-key")));
}

/// Two `ref` rows that differ only in `roles` share their sort key, so their bytes decide.
#[test]
fn ties_in_the_sort_key_are_broken_by_the_bytes_of_the_row() {
    let read = r#"{"from":"cargo:demo:lib/","to":"cargo:demo:lib/views/","rel":"ref","roles":["read"],"sites":[["src/lib.rs",3,0,3,1]],"src":"core:reference-in-body"}"#;
    let plain = r#"{"from":"cargo:demo:lib/","to":"cargo:demo:lib/views/","rel":"ref","roles":[],"sites":[["src/lib.rs",2,8,2,13],["src/lib.rs",4,8,4,13]],"src":"core:reference-in-body"}"#;
    let ordered = with(golden(), "relations.jsonl", |t| {
        t.replacen(plain, &format!("{read}\n{plain}"), 1)
    });
    let ordered = with(ordered, "manifest.json", |t| {
        t.replace(r#""relations":27"#, r#""relations":28"#)
    });
    assert_eq!(check(&ordered), []);
    let reversed = with(ordered.clone(), "relations.jsonl", |t| {
        t.replacen(&format!("{read}\n{plain}"), &format!("{plain}\n{read}"), 1)
    });
    assert_eq!(check(&reversed), [("relations.jsonl", "unsorted")]);
}

/// One `skipped-file` row stands for one distinct file and code of a layer, wherever its
/// repetition sorts and whatever unknown fields either copy carries.
#[test]
fn a_skipped_file_fact_is_written_once() {
    let gaps = |rows: &[&str]| {
        let files = appended(golden(), "gaps.jsonl", rows);
        let count = rows.len();
        with(files, "manifest.json", |t| {
            t.replace(r#""gaps":0"#, &format!(r#""gaps":{count}"#))
        })
    };
    let fact =
        r#"{"gap":"skipped-file","file":"a.rs","layer":"base","code":"x","src":"adapter:x/base"}"#;
    assert_eq!(
        check(&gaps(&[fact, fact])),
        [("gaps.jsonl", "duplicate-row")]
    );
    // Sorted by bytes, another row lies between the two copies of the fact.
    let with_extra = r#"{"gap":"skipped-file","aa":1,"file":"a.rs","layer":"base","code":"x","src":"adapter:x/base"}"#;
    let between =
        r#"{"gap":"skipped-file","file":"a.rs","layer":"base","code":"w","src":"adapter:x/base"}"#;
    let found = validate::validate(&gaps(&[with_extra, between, fact]), None).expect("own version");
    assert_eq!(codes(&found), [("gaps.jsonl", "duplicate-row")]);
    assert_eq!(found[0].line, Some(3), "{found:?}");
    // Another layer or another code is another fact.
    let other_layer = r#"{"gap":"skipped-file","file":"a.rs","layer":"syntax","code":"x","src":"adapter:x/syntax"}"#;
    assert_eq!(check(&gaps(&[between, fact, other_layer])), []);
}
