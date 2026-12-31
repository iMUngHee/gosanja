use gosanja_core::validate;
use gosanja_core::write::SnapshotFiles;
use gosanja_schema::compat::Version;

use crate::fixture::{appended, check, codes, golden, with};

/// A schema-1.1 snapshot whose entity `m:p:a/F#` uses a role 1.0 does not define.
fn newer(extra: &[(&str, &str)]) -> SnapshotFiles {
    let mut files = SnapshotFiles {
        manifest: Some(
            br#"{"format":"gosanja-snapshot","schema":"1.1","tool":{"name":"gosanja","version":"9"},"project":{"name":"p"},"scopes":[{"path":".","indexers":[],"layers":{"base":"present","syntax":"partial","calls":"absent","build":"absent"},"builds":[]}],"counts":{"files":0,"entities":0,"externals":0,"relations":0,"syntax":0,"gaps":0,"targets":0,"dropped_local_references":0}}"#
                .to_vec(),
        ),
        files: Some(Vec::new()),
        entities: Some(
            concat!(
                r#"{"key":"m:p:a/","role":"container","name":"a","virtual":true,"src":"core:containment"}"#,
                "\n",
                r#"{"key":"m:p:a/F#","role":"future","name":"F","parent":"m:p:a/","virtual":true,"src":"core:containment"}"#,
                "\n",
            )
            .as_bytes()
            .to_vec(),
        ),
        externals: Some(Vec::new()),
        relations: Some(Vec::new()),
        syntax: Some(Vec::new()),
        targets: Some(Vec::new()),
        gaps: Some(Vec::new()),
        unreadable: Vec::new(),
    };
    for (name, row) in extra {
        files = appended(files, name, &[row]);
    }
    files
}

fn read(files: &SnapshotFiles, minor: u32) -> validate::ReadSnapshot {
    validate::read(files, Version::new(1, minor)).expect("same major")
}

#[test]
fn a_snapshot_of_the_previous_version_is_read_and_an_older_one_refused() {
    let stamped = |version: &str| {
        with(golden(), "manifest.json", |t| {
            t.replace(r#""schema":"0.11""#, &format!(r#""schema":"{version}""#))
        })
    };
    assert_eq!(check(&stamped("0.9")), []);
    for refused in ["0.8", "0.13"] {
        assert!(
            validate::check_version(&stamped(refused)).is_err(),
            "{refused}"
        );
    }
}

#[test]
fn a_newer_manifest_is_not_held_to_this_schema() {
    assert_eq!(codes(&read(&newer(&[]), 0).diagnostics), []);
}

#[test]
fn every_closed_field_of_a_relation_is_checked_for_unknown_values() {
    let rows = [
        r#"{"from":"m:p:a/","to":"m:p:a/","rel":"ref","roles":["future"],"sites":[],"src":"core:reference-in-body"}"#,
        r#"{"from":"m:p:a/","to":"m:p:a/","rel":"call","mechanism":"future","resolution":"direct","evidence":[{}],"src":"core:reference-in-body"}"#,
        r#"{"from":"m:p:a/","to":"m:p:a/","rel":"call","mechanism":"static","resolution":"future","evidence":[{}],"src":"core:reference-in-body"}"#,
    ];
    for row in rows {
        let files = newer(&[("relations.jsonl", row)]);
        let newer_reader = read(&files, 0);
        assert_eq!(
            (newer_reader.relations.len(), newer_reader.skipped),
            (0, 2),
            "{row}"
        );
        let same = read(&files, 1);
        assert!(
            codes(&same.diagnostics).contains(&("relations.jsonl", "unknown-value")),
            "{row}"
        );
    }
}

#[test]
fn unknown_gap_layers_and_nested_outline_kinds_are_unknown_values() {
    let gap = r#"{"gap":"symbol-collision","keys":["m:p:a/","m:p:a/~1","m:p:a/~2"],"layer":"future","src":"core:identity"}"#;
    let syntax = r#"{"key":"m:p:a/","outline":[{"k":"branch","range":[0,0,0,1],"children":[{"k":"future","range":[0,0,0,1]}]}],"src":"adapter:x/syntax"}"#;
    for (name, row) in [("gaps.jsonl", gap), ("syntax.jsonl", syntax)] {
        let read = read(&newer(&[(name, row)]), 0);
        assert_eq!(read.skipped, 2, "{name}");
        assert_eq!((read.gaps.len(), read.syntax.len()), (0, 0), "{name}");
        assert_eq!(read.entities.len(), 1, "{name}");
    }
}

#[test]
fn a_newer_gap_kind_may_name_the_base_layer() {
    let gap = r#"{"gap":"future","file":"a.rs","layer":"base","src":"adapter:x/base"}"#;
    let newer_reader = read(&newer(&[("gaps.jsonl", gap)]), 0);
    // The entity of `newer` with an unknown role is the other skipped row.
    assert_eq!((newer_reader.gaps.len(), newer_reader.skipped), (0, 2));
    assert_eq!(codes(&newer_reader.diagnostics), []);
}

#[test]
fn everything_that_depends_on_a_skipped_row_is_skipped_and_counted() {
    let files = newer(&[
        (
            "relations.jsonl",
            r#"{"from":"m:p:a/","to":"m:p:a/F#","rel":"ref","roles":[],"sites":[],"src":"core:reference-in-body"}"#,
        ),
        (
            "relations.jsonl",
            r#"{"from":"m:p:a/F#","to":"m:p:a/","rel":"ref","roles":[],"sites":[],"src":"core:reference-in-body"}"#,
        ),
        (
            "relations.jsonl",
            r#"{"from":"m:p:a/","to":"m:p:a/","rel":"ref","roles":[],"sites":[],"src":"core:reference-in-body"}"#,
        ),
        (
            "syntax.jsonl",
            r#"{"key":"m:p:a/F#","src":"adapter:x/syntax"}"#,
        ),
        (
            "syntax.jsonl",
            r#"{"key":"m:p:a/","src":"adapter:x/syntax"}"#,
        ),
        (
            "gaps.jsonl",
            r#"{"gap":"symbol-collision","keys":["m:p:a/F#","m:p:a/F#~1","m:p:a/F#~2"],"src":"core:identity"}"#,
        ),
        (
            "gaps.jsonl",
            r#"{"gap":"symbol-collision","keys":["m:p:a/","m:p:a/~1","m:p:a/~2"],"src":"core:identity"}"#,
        ),
        (
            "gaps.jsonl",
            r#"{"gap":"symbol-collision","keys":["m:p:a/","m:p:a/~3","m:p:a/~4"],"src":"core:identity"}"#,
        ),
    ]);
    let read = read(&files, 0);
    assert_eq!(read.entities.len(), 1);
    assert_eq!(
        (read.relations.len(), read.syntax.len(), read.gaps.len()),
        (1, 1, 2)
    );
    // The entity itself, two relations, one syntax row and one gap.
    assert_eq!(read.skipped, 5);
}

/// `A#` sorts before `G#`, its parent, which depends on the skipped `F#`: one pass over the
/// entities in key order skips `G#` and keeps `A#`, so the skip must repeat until nothing changes.
#[test]
fn a_chain_of_dependents_is_skipped_to_its_end() {
    let mut files = newer(&[]);
    files.entities = Some(
        concat!(
            r#"{"key":"m:p:a/","role":"container","name":"a","virtual":true,"src":"core:containment"}"#,
            "\n",
            r#"{"key":"m:p:a/A#","role":"type","name":"A","parent":"m:p:a/G#","virtual":true,"src":"core:containment"}"#,
            "\n",
            r#"{"key":"m:p:a/F#","role":"future","name":"F","parent":"m:p:a/","virtual":true,"src":"core:containment"}"#,
            "\n",
            r#"{"key":"m:p:a/G#","role":"type","name":"G","parent":"m:p:a/F#","virtual":true,"src":"core:containment"}"#,
            "\n",
        )
        .as_bytes()
        .to_vec(),
    );
    let read = read(&files, 0);
    let kept: Vec<&str> = read.entities.iter().map(|(_, e)| e.key.as_str()).collect();
    assert_eq!(kept, ["m:p:a/"]);
    assert_eq!(read.skipped, 3);
}

/// An unknown `layer` on a gap from an adapter's syntax layer also fails the conditional
/// `const` that ties that provenance to the syntax layer; both errors sit on the field that
/// holds the unknown value, so the row is skipped. An error on any other field makes it
/// malformed.
#[test]
fn errors_on_the_field_holding_an_unknown_value_belong_to_that_value() {
    let skipped = read(
        &newer(&[(
            "gaps.jsonl",
            r#"{"gap":"missing-layer","layer":"future","src":"adapter:x/syntax"}"#,
        )]),
        0,
    );
    assert_eq!(codes(&skipped.diagnostics), []);
    assert_eq!((skipped.gaps.len(), skipped.skipped), (0, 2));

    let malformed = read(
        &newer(&[(
            "gaps.jsonl",
            r#"{"gap":"missing-layer","layer":"future","code":"not a code","src":"adapter:x/syntax"}"#,
        )]),
        0,
    );
    assert_eq!(codes(&malformed.diagnostics), [("gaps.jsonl", "schema")]);
    assert_eq!(malformed.skipped, 1);
}

/// Every closed enumeration counts, not only those a table happens to check by hand.
#[test]
fn an_unknown_value_in_any_closed_field_is_skipped() {
    let read = read(
        &newer(&[(
            "gaps.jsonl",
            r#"{"gap":"failed-layer","layer":"syntax","detail":"future","src":"adapter:x/syntax"}"#,
        )]),
        0,
    );
    assert_eq!(codes(&read.diagnostics), []);
    assert_eq!((read.gaps.len(), read.skipped), (0, 2));
}
