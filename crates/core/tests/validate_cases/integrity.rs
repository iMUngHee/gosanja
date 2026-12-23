use gosanja_core::validate;
use gosanja_core::write::{self, SnapshotFiles};

use crate::fixture::{appended, check, golden, joined, with};
use crate::support::{
    DEF, MemSource, REF, build, doc, fixture, implementing, index, occ, read_dir,
};

#[test]
fn an_external_that_is_also_an_entity_is_reported() {
    let files = with(golden(), "externals.jsonl", |t| {
        t.replace(
            r#""key":"cargo:std:lib/""#,
            r#""key":"cargo:demo:lib/views/render().""#,
        )
    });
    assert!(check(&files).contains(&("externals.jsonl", "duplicate-key")));
}

#[test]
fn a_relation_written_twice_is_reported_and_a_repeated_gap_is_not() {
    let twice = with(golden(), "relations.jsonl", |t| {
        let first = t.lines().next().expect("a row");
        format!("{first}\n{t}")
    });
    let twice = with(twice, "manifest.json", |t| {
        t.replace(r#""relations":27"#, r#""relations":28"#)
    });
    assert_eq!(check(&twice), [("relations.jsonl", "duplicate-row")]);

    let gap = r#"{"gap":"unattributed-references","file":"src/lib.rs","count":1,"src":"core:reference-in-body"}"#;
    let gaps = appended(golden(), "gaps.jsonl", &[gap, gap]);
    let gaps = with(gaps, "manifest.json", |t| {
        t.replace(r#""gaps":0"#, r#""gaps":2"#)
    });
    assert_eq!(check(&gaps), []);
}

/// The sort key of `relations.jsonl` is (`from`, `rel`, `to`, …), which is not the byte order
/// of a row that starts `from`, `to`, `rel`.
#[test]
fn relations_sort_by_rel_before_to() {
    let sources = MemSource::with(&[("a.rs", &format!("{}\n", "x".repeat(40)).repeat(10))]);
    let mut document = doc(
        "a.rs",
        vec![
            occ("s m p 1 T#m().", DEF, &[0, 0, 1], &[0, 0, 5, 0]),
            occ("s m p 1 A#", REF, &[1, 0, 1], &[]),
        ],
    );
    document.symbols = vec![implementing("s m p 1 T#m().", &["s m p 1 Z#"])];
    let files = write::serialise(&build(&index("t", vec![document]), &sources));
    let text = String::from_utf8(files.relations.clone().expect("relations")).expect("utf-8");
    let rels: Vec<_> = text
        .lines()
        .map(|l| (l.contains("\"implements\""), l.contains("m:p:Z#")))
        .collect();
    assert_eq!(rels, [(true, true), (false, false)]);
    let byte_order = with(files, "relations.jsonl", |t| {
        let mut lines: Vec<&str> = t.lines().collect();
        lines.reverse();
        joined(&lines)
    });
    assert_eq!(check(&byte_order), [("relations.jsonl", "unsorted")]);
}

/// A snapshot with a collision group, its members and a virtual container, from the engine.
fn variants() -> SnapshotFiles {
    let text = format!("{}\n", "x".repeat(40)).repeat(10);
    let sources = MemSource::with(&[("a.rs", &text), ("b.rs", &text)]);
    write::serialise(&build(
        &index(
            "t",
            vec![
                doc("a.rs", vec![occ("s m p 1 P/f().", DEF, &[0, 0, 1], &[])]),
                doc("b.rs", vec![occ("s m p 1 P/f().", DEF, &[0, 0, 1], &[])]),
            ],
        ),
        &sources,
    ))
}

/// The entity schema states the four variants, so a row that is none of them fails it.
#[test]
fn each_entity_variant_needs_its_own_fields() {
    assert_eq!(check(&variants()), []);
    let group = r#"{"key":"m:p:P/f().","symbol":"s m p 1 P/f().","role":"callable","name":"f","parent":"m:p:P/","group":true,"src":"core:identity"}"#;
    let virtual_row =
        r#"{"key":"m:p:P/","role":"container","name":"P","virtual":true,"src":"core:containment"}"#;
    let member = r#"{"key":"m:p:P/f().~1","symbol":"s m p 1 P/f().","role":"callable","name":"f","parent":"m:p:P/","member_of":"m:p:P/f().","def":{"file":"a.rs","name":[0,0,0,1]},"src":"scip:t"}"#;
    let def = r#","def":{"file":"a.rs","name":[0,0,0,1]}"#;
    let cases = [
        (group, group.replace(r#""symbol":"s m p 1 P/f().","#, "")),
        (
            group,
            group.replace(r#","group":true"#, &format!(r#","group":true{def}"#)),
        ),
        (
            virtual_row,
            virtual_row.replace(r#""role":"container","#, ""),
        ),
        (
            virtual_row,
            virtual_row.replace(r#","virtual":true"#, &format!(r#","virtual":true{def}"#)),
        ),
        (member, member.replace(r#""symbol":"s m p 1 P/f().","#, "")),
        (member, member.replace(r#""role":"callable","#, "")),
        (member, member.replace(def, "")),
    ];
    for (row, broken) in cases {
        let files = with(variants(), "entities.jsonl", |t| t.replace(row, &broken));
        assert!(
            check(&files).contains(&("entities.jsonl", "schema")),
            "{broken}"
        );
    }
}

#[test]
fn parents_and_groups_must_exist() {
    let files = with(golden(), "entities.jsonl", |t| {
        t.replacen(
            r#""parent":"cargo:demo:lib/views/""#,
            r#""parent":"cargo:demo:gone/""#,
            1,
        )
    });
    assert_eq!(check(&files), [("entities.jsonl", "dangling-key")]);
}

// The reader under a newer minor.

#[test]
fn symbols_are_global_in_both_tables() {
    for (file, bad) in [
        ("entities.jsonl", "local 4"),
        ("externals.jsonl", "malformed"),
        ("entities.jsonl", "malformed"),
        ("externals.jsonl", "local 4"),
    ] {
        let files = with(golden(), file, |text| {
            let (line, rest) = text.split_once('\n').unwrap();
            let mut row: serde_json::Value = serde_json::from_str(line).unwrap();
            row["symbol"] = bad.into();
            format!("{row}\n{rest}")
        });
        assert!(check(&files).contains(&(file, "invalid-symbol")));
    }
}

/// The first external row of the golden, with `edit` applied to its JSON object.
fn first_external(edit: impl Fn(&mut serde_json::Value)) -> SnapshotFiles {
    with(golden(), "externals.jsonl", |text| {
        let (line, rest) = text.split_once('\n').unwrap();
        let mut row: serde_json::Value = serde_json::from_str(line).unwrap();
        edit(&mut row);
        format!("{row}\n{rest}")
    })
}

#[test]
fn an_external_package_must_be_the_one_its_symbol_states() {
    for field in ["manager", "name", "version"] {
        let files = first_external(|row| row["package"][field] = "other".into());
        let diagnostics = validate::validate(&files, None).expect("own version");
        let found: Vec<_> = diagnostics
            .iter()
            .filter(|d| d.code == "package-mismatch")
            .map(|d| (d.file, d.line))
            .collect();
        assert_eq!(found, [("externals.jsonl", Some(1))], "{field}");
    }
}

#[test]
fn a_package_part_is_compared_unescaped() {
    let symbol = "rust-analyzer a  b alloc https://github.com/rust-lang/rust/library/alloc fmt/";
    let agreeing = first_external(|row| {
        row["symbol"] = symbol.into();
        row["package"]["manager"] = "a b".into();
    });
    assert!(!check(&agreeing).contains(&("externals.jsonl", "package-mismatch")));
    let escaped = first_external(|row| {
        row["symbol"] = symbol.into();
        row["package"]["manager"] = "a  b".into();
    });
    assert!(check(&escaped).contains(&("externals.jsonl", "package-mismatch")));
}

#[test]
fn every_row_of_a_repeated_symbol_is_compared() {
    let text = String::from_utf8(golden().externals.unwrap()).unwrap();
    let first = text.lines().next().unwrap();
    let mut copy: serde_json::Value = serde_json::from_str(first).unwrap();
    copy["key"] = "zzz:repeated:fmt/".into();
    copy["package"]["name"] = "other".into();
    let rows = text.lines().count();
    let files = appended(golden(), "externals.jsonl", &[&copy.to_string()]);
    let diagnostics = validate::validate(&files, None).expect("own version");
    let found: Vec<_> = diagnostics
        .iter()
        .filter(|d| d.code == "package-mismatch")
        .map(|d| d.line)
        .collect();
    assert_eq!(found, [Some(rows + 1)]);
}

#[test]
fn a_parent_cycle_is_diagnosed() {
    let files = with(golden(), "entities.jsonl", |s| {
        s.replacen(
            r#""name":"views","parent":"cargo:demo:lib/","#,
            r#""name":"views","parent":"cargo:demo:lib/views/Joined#","#,
            1,
        )
    });
    assert!(check(&files).contains(&("entities.jsonl", "parent-cycle")));
}

#[test]
fn a_member_edge_closes_a_parent_cycle() {
    let files = read_dir(&fixture("diff-basic").join("old/expected"));
    let files = with(files, "entities.jsonl", |text| {
        text.replacen(
            r#""parent":"cargo:diff-basic:shared/","group":true"#,
            r#""parent":"cargo:diff-basic:shared/crate/~1","group":true"#,
            1,
        )
    });
    assert!(check(&files).contains(&("entities.jsonl", "parent-cycle")));
}
