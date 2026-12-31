//! `structure cycles` lists what reaches itself, and what splits it.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::support::{
    WORKSPACE, assert_status, gosanja, key, mark, path_text, read_rows, reference, snapshot,
    update_manifest, write_rows,
};

/// Two triangles that hold each other over 2 and 1 directions, a pair, a file that uses both, and
/// one that both use.
fn world(root: &Path, name: &str, gaps: &[Value]) -> PathBuf {
    let files = [
        ("a1", "a/1.rs"),
        ("a2", "a/2.rs"),
        ("a3", "a/3.rs"),
        ("b1", "b/1.rs"),
        ("b2", "b/2.rs"),
        ("b3", "b/3.rs"),
        ("c1", "c/1.rs"),
        ("c2", "c/2.rs"),
        ("end", "end.rs"),
        ("main", "main.rs"),
    ];
    let place = |name: &str| files.iter().find(|file| file.0 == name).expect("a file").1;
    let uses: [(&str, &str, &[u32]); 15] = [
        ("a1", "a2", &[1]),
        ("a2", "a3", &[1]),
        ("a3", "a1", &[1]),
        ("b1", "b2", &[1]),
        ("b2", "b3", &[1]),
        ("b3", "b1", &[1]),
        ("a3", "b1", &[4, 7]),
        ("b3", "a1", &[2]),
        ("b3", "a2", &[3]),
        ("c1", "c2", &[8, 9]),
        ("c2", "c1", &[5]),
        ("main", "a1", &[1]),
        ("main", "c1", &[2]),
        ("a1", "end", &[2]),
        ("c1", "end", &[2]),
    ];
    let mut relations: Vec<_> = uses
        .iter()
        .map(|&(from, to, lines)| reference(from, to, place(from), lines))
        .collect();
    // A second reference on line 5.
    let sites = relations[6]["sites"].as_array_mut().expect("sites");
    sites.insert(1, json!(["a/3.rs", 4, 2, 4, 3]));
    snapshot(root, name, &files, relations, gaps)
}

fn cycles(root: &Path, args: &[&str]) -> String {
    let output = gosanja(root, &[&["structure", "cycles"], args].concat());
    assert_status(&output, 0);
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    String::from_utf8(output.stdout).expect("UTF-8")
}

fn refused(root: &Path, args: &[&str]) -> String {
    let output = gosanja(root, &[&["structure", "cycles"], args].concat());
    assert_status(&output, 2);
    assert_eq!(output.stdout, b"");
    String::from_utf8(output.stderr).expect("UTF-8")
}

#[test]
fn each_cycle_names_the_directions_that_split_it_with_what_they_leave() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    mark(&world(root, "map", &[]), &[], &[]);
    let text = cycles(root, &["map"]);
    let (text, read) = text
        .split_once("\nRead from snapshot sha256:")
        .expect("the last line");
    assert_eq!(read.len(), 65, "{read}");
    assert_eq!(
        text,
        "\
2 cycles with 8 of 10 files. Tests are left out.

6 files with 9 directions between them
  a/1.rs
  a/2.rs
  a/3.rs
  b/1.rs
  b/2.rs
  b/3.rs
  Removing any one of 5 directions splits it. The most effective first:
    a/2.rs -> a/3.rs
      1 reference to a3 at a/2.rs:2
      leaves a cycle of 3 files, and 3 files in none
    b/1.rs -> b/2.rs
      1 reference to b2 at b/1.rs:2
      leaves a cycle of 3 files, and 3 files in none
    b/2.rs -> b/3.rs
      1 reference to b3 at b/2.rs:2
      leaves a cycle of 3 files, and 3 files in none
    a/3.rs -> b/1.rs
      3 references to b1 at a/3.rs:5,8
      leaves cycles of 3 and 3 files
    a/1.rs -> a/2.rs
      1 reference to a2 at a/1.rs:2
      leaves a cycle of 5 files, and 1 file in none

2 files with 2 directions between them
  c/1.rs
  c/2.rs
  Removing either direction ends it:
    c/2.rs -> c/1.rs
      1 reference to c1 at c/2.rs:6
    c/1.rs -> c/2.rs
      2 references to c2 at c/1.rs:9,10
"
    );
}

#[test]
fn a_cycle_only_tests_close_counts_when_the_snapshot_does_not_tell_tests() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [("lib", "src/lib.rs"), ("check", "tests/check.rs")];
    let uses = || {
        vec![
            reference("check", "lib", "tests/check.rs", &[1]),
            reference("lib", "check", "src/lib.rs", &[1]),
        ]
    };
    mark(
        &snapshot(root, "marked", &files, uses(), &[]),
        &["tests/check.rs"],
        &[],
    );
    snapshot(root, "bare", &files, uses(), &[]);
    let marked = cycles(root, &["marked"]);
    assert!(
        marked.starts_with("No cycle among 1 file. Tests are left out.\n\nRead "),
        "{marked}"
    );
    let bare = cycles(root, &["bare"]);
    assert!(
        bare.starts_with("1 cycle with 2 of 2 files. Tests count like other code.\n"),
        "{bare}"
    );
}

#[test]
fn a_name_on_the_path_to_a_rust_item_is_no_direction_to_its_file() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [("item", "src/item.rs"), ("lib", "src/lib.rs")];
    let uses = vec![
        reference("item", "lib", "src/item.rs", &[1]),
        reference("lib", "item", "src/lib.rs", &[1]),
    ];
    let map = snapshot(root, "map", &files, uses, &[]);
    mark(&map, &[], &[]);
    assert!(cycles(root, &["map"]).starts_with("1 cycle with 2 of 2 files."));
    let mut entities = read_rows(&map, "entities");
    entities[1]["kind"] = json!("rust:module");
    write_rows(&map, "entities", &entities);
    let text = cycles(root, &["map"]);
    assert!(
        text.starts_with(
            "No cycle among 2 files. Tests are left out. References to rust:module are left out.\n"
        ),
        "{text}"
    );
}

#[test]
fn a_rule_of_the_policy_decides_what_is_grouped_and_counted() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    world(root, "map", &[]);
    let policy = r#"
format-version = 1
[scope]
include = ["a/", "b/", "main.rs"]
[[module]]
name = "first"
paths = ["a/"]
[[module]]
name = "second"
paths = ["b/"]
[[module]]
name = "start"
paths = ["main.rs"]
[[rule]]
name = "directions"
kind = "allowed-dependencies"
group-by = "module"
allowed = []
"#;
    fs::write(root.join("gosanja.toml"), policy).expect("policy");
    fs::write(root.join("other.toml"), WORKSPACE).expect("policy");
    let text = cycles(root, &["map", "--rule", "directions"]);
    let (text, _) = text.split_once("\nRead from ").expect("the last line");
    assert_eq!(
        text,
        "\
1 cycle with 2 of 3 modules. Tests count like other code.

2 modules with 2 directions between them
  first
  second
  Removing either direction ends it:
    second -> first
      2 references to a1, a2 at b/3.rs:3,4
    first -> second
      3 references to b1 at a/3.rs:5,8
"
    );
    let same = cycles(
        root,
        &["map", "--rule", "directions", "--config", "gosanja.toml"],
    );
    assert!(same.starts_with(text), "{same}");

    let no_rule = refused(
        root,
        &["map", "--rule", "directions", "--config", "other.toml"],
    );
    assert_eq!(no_rule, "gosanja: the policy has no rule directions\n");
    for (args, why) in [
        (
            vec!["map", "--config", "other.toml"],
            "--config and --snapshot-config need --rule",
        ),
        (
            vec!["map", "--snapshot-config"],
            "--config and --snapshot-config need --rule",
        ),
        (vec![], "expected structure cycles SNAPSHOT"),
        (vec!["map", "map"], "expected structure cycles SNAPSHOT"),
    ] {
        let message = refused(root, &args);
        assert!(
            message.starts_with(&format!(
                "gosanja: {why}\nusage:\n  gosanja structure cycles "
            )),
            "{message}"
        );
    }
    // What the rule permits does not matter, so a permission for tests needs no layer.
    let tests = r#"allowed = [{ from = "first", to = "second", scope = "test" }]"#;
    fs::write(
        root.join("gosanja.toml"),
        policy.replace("allowed = []", tests),
    )
    .expect("policy");
    assert_eq!(cycles(root, &["map", "--rule", "directions"]), same,);
    let marks = policy.replace("allowed = []", "allowed = []\nexclude-tests = true");
    fs::write(root.join("gosanja.toml"), marks).expect("policy");
    let message = refused(root, &["map", "--rule", "directions"]);
    assert!(
        message.contains("the snapshot lacks a layer that the rule needs"),
        "{message}"
    );
    assert_status(&gosanja(root, &["structure", "cycles", "missing"]), 3);
}

#[test]
fn a_long_answer_is_cut_and_says_what_is_left_out() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    // A ring of 14 files, in which each one uses the next, and 11 pairs.
    let names: Vec<_> = (0..14)
        .map(|n| format!("r{n:02}"))
        .chain((0..22).map(|n| format!("z{n:02}")))
        .collect();
    let paths: Vec<_> = names.iter().map(|name| format!("{name}.rs")).collect();
    let next = |n: usize| if n < 14 { (n + 1) % 14 } else { n ^ 1 };
    let lines: Vec<_> = (0..10).collect();
    let uses = (0..36)
        .map(|n| reference(&names[n], &names[next(n)], &paths[n], &lines))
        .collect();
    let files: Vec<_> = names
        .iter()
        .map(String::as_str)
        .zip(paths.iter().map(String::as_str))
        .collect();
    snapshot(root, "map", &files, uses, &[]);
    let text = cycles(root, &["map"]);
    for line in [
        "12 cycles with 36 of 36 files. Tests count like other code.",
        "  and 2 more files (--all lists them)",
        "    r00.rs -> r01.rs",
        "      10 references to r01 at r00.rs:1,2,3,4,5,6,7,8 and 2 more lines (--all lists them)",
        "      leaves no cycle",
        "    and 9 more directions (--all lists them)",
        "and 2 more cycles (--all lists them)",
    ] {
        assert!(text.lines().any(|other| other == line), "{line}\n{text}");
    }
    let all = cycles(root, &["map", "--all"]);
    assert!(!all.contains("--all"), "{all}");
    assert_eq!(all.matches(" -> ").count(), 36);
    assert_eq!(all.matches("Removing").count(), 12);
}

#[test]
fn a_cycle_that_no_single_direction_splits_says_so() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [("a", "a.rs"), ("b", "b.rs"), ("c", "c.rs")];
    let uses = files
        .iter()
        .flat_map(|&(from, file)| {
            files
                .iter()
                .filter(move |(to, _)| *to != from)
                .map(move |(to, _)| reference(from, to, file, &[1]))
        })
        .collect();
    snapshot(root, "map", &files, uses, &[]);
    let text = cycles(root, &["map"]);
    assert!(
        text.contains("  c.rs\n  Removing a single direction does not split it.\n\nRead "),
        "{text}"
    );
}

/// The definition of one file implements that of another.
fn implements(from: &str, to: &str, sites: &Value) -> Value {
    json!({"from":key(from), "to":key(to), "rel":"implements", "sites":sites, "src":"scip:fixture"})
}

/// Modules named after the directory of their files, and one rule about them.
fn modules(names: &[&str], rule: &str) -> String {
    let mut modules = String::new();
    for name in names {
        writeln!(
            modules,
            "[[module]]\nname = \"{name}\"\npaths = [\"{name}/\"]"
        )
        .expect("text");
    }
    format!(
        "format-version = 1\n[scope]\ninclude = [\".\"]\n{modules}[[rule]]\nname = \"directions\"\n\
         kind = \"allowed-dependencies\"\ngroup-by = \"module\"\nallowed = []\n{rule}"
    )
}

#[test]
fn the_largest_cycle_and_the_most_frequent_name_come_first() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [
        ("a", "a/lib.rs"),
        ("b1", "b/1.rs"),
        ("b2", "b/2.rs"),
        ("b3", "b/3.rs"),
        ("b4", "b/4.rs"),
        ("b5", "b/5.rs"),
        ("b6", "b/6.rs"),
        ("b7", "b/7.rs"),
        ("x", "x/lib.rs"),
        ("y", "y/lib.rs"),
        ("z", "z/lib.rs"),
    ];
    let mut uses: Vec<_> = (1..=7)
        .map(|n| {
            let lines: &[u32] = if n == 6 { &[7, 8, 9] } else { &[1] };
            reference("a", &format!("b{n}"), "a/lib.rs", lines)
        })
        .collect();
    // The one direction back has two kinds of relation at its place.
    uses.push(reference("b2", "a", "b/2.rs", &[2]));
    uses.push(implements("b3", "a", &json!([["b/3.rs", 0, 0, 0, 1]])));
    for (from, to) in [("x", "y"), ("y", "z"), ("z", "x")] {
        uses.push(reference(from, to, &format!("{from}/lib.rs"), &[1]));
    }
    snapshot(root, "map", &files, uses, &[]);
    let names = ["a", "b", "x", "y", "z"];
    let policy = modules(&names, "relations = [\"ref\", \"implements\"]\n");
    fs::write(root.join("gosanja.toml"), &policy).expect("policy");
    let text = cycles(root, &["map", "--rule", "directions"]);
    let (_, text) = text.split_once("\n\n").expect("the first line");
    let (ring, pair) = text.split_once("\n\n").expect("two cycles");
    assert!(
        ring.starts_with("3 modules with 3 directions between them\n  x\n  y\n  z\n"),
        "{ring}"
    );
    assert!(
        pair.starts_with(
            "2 modules with 2 directions between them\n  a\n  b\n  Removing either direction ends it:\n    \
             b -> a\n      1 reference to a; 1 implementation of a at b/2.rs:3, b/3.rs:1\n    \
             a -> b\n      9 references to b6, b1, b2, b3, b4 and 2 more at a/lib.rs:2,8,9,10\n"
        ),
        "{pair}"
    );
    let only = policy.replace("\"ref\", ", "");
    fs::write(root.join("gosanja.toml"), only).expect("policy");
    let text = cycles(root, &["map", "--rule", "directions"]);
    assert!(text.starts_with("No cycle among 5 modules."), "{text}");
}

#[test]
fn a_direction_lists_every_reference_also_when_the_rule_reads_the_first() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [("a", "a/lib.rs"), ("b", "b/lib.rs")];
    let uses = vec![
        reference("a", "b", "a/lib.rs", &[1, 4, 6]),
        reference("b", "a", "b/lib.rs", &[1]),
    ];
    snapshot(root, "map", &files, uses, &[]);
    for sites in [
        "test-site-pattern = '(^|/)tests/'\n",
        "reference-site = \"first\"\n",
    ] {
        let policy = modules(&["a", "b"], sites);
        fs::write(root.join("gosanja.toml"), policy).expect("policy");
        let text = cycles(root, &["map", "--rule", "directions"]);
        assert!(
            text.contains("    a -> b\n      3 references to b at a/lib.rs:2,5,7\n"),
            "{text}"
        );
    }
}

const LARGER: &str =
    "There can be more or larger cycles, and removing a direction can leave one whole.";
const MORE: &str = "      It can have more references than these.\n";

#[test]
fn what_the_snapshot_does_not_settle_is_named() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let lost = json!({"gap":"source-unavailable", "file":"c/1.rs", "src":"scip:fixture"});
    world(root, "one", std::slice::from_ref(&lost));
    let text = cycles(root, &["one"]);
    assert!(
        text.contains(&format!(
            "\n\nNot covered above\n  \
             The snapshot does not settle every reference from or to c/1.rs. {LARGER}\n\nRead "
        )),
        "{text}"
    );
    // Both directions of the pair have an end at that file. The other cycle has none.
    assert_eq!(text.matches(MORE).count(), 2, "{text}");
    assert!(
        text.contains(&format!("to c1 at c/2.rs:6\n{MORE}")),
        "{text}"
    );
    let outside =
        json!({"gap":"document-outside-root", "layer":"base", "count":1, "src":"scip:fixture"});
    world(root, "both", &[outside.clone(), lost]);
    world(root, "any", &[outside]);
    // What is known to be open at one file is still told apart from the rest.
    let text = cycles(root, &["both"]);
    assert_eq!(text.matches(MORE).count(), 2, "{text}");
    let text = cycles(root, &["any"]);
    let open = format!("\n  The snapshot can lack references from or to any file. {LARGER}\n");
    assert!(text.contains(&open), "{text}");
    assert!(!text.contains(MORE), "{text}");
    // Only what the file refers to is in doubt.
    let moved = json!({"gap":"position-out-of-range", "file":"a/3.rs", "layer":"base", "count":2,
                       "src":"adapter:fixture/base"});
    world(root, "from", &[moved]);
    let text = cycles(root, &["from"]);
    assert_eq!(text.matches(MORE).count(), 1, "{text}");
    assert!(
        text.contains("every reference from or to a/3.rs. "),
        "{text}"
    );
    assert!(
        text.contains(&format!("3 references to b1 at a/3.rs:5,8\n{MORE}")),
        "{text}"
    );
}

#[test]
fn a_target_with_several_places_counts_for_the_one_file_that_holds_them() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [("a", "a.ts"), ("b", "b.ts"), ("c", "c.ts")];
    let uses = vec![
        reference("a", "b", "a.ts", &[1]),
        reference("b", "a", "b.ts", &[1]),
        reference("c", "a", "c.ts", &[1]),
    ];
    let map = snapshot(root, "map", &files, uses, &[]);
    let whole = read_rows(&map, "entities");
    let mut entities = whole.clone();
    // Two overloads of one function, which references name together.
    let overloads: Vec<_> = (1..=2)
        .map(|n| {
            let mut row = whole[0].clone();
            row["key"] = json!(format!("{}~{n}", key("a")));
            row["member_of"] = json!(key("a"));
            row["def"]["name"] = json!([n, 0, n, 1]);
            row["def"]["body"] = json!([n, 0, n, 9]);
            row
        })
        .collect();
    let row = entities[0].as_object_mut().expect("entity");
    row.remove("def");
    row.remove("kind");
    row.insert("group".into(), json!(true));
    row.insert("src".into(), json!("core:identity"));
    entities.splice(1..1, overloads);
    write_rows(&map, "entities", &entities);
    let count = json!(entities.len());
    update_manifest(&map, |manifest| manifest["counts"]["entities"] = count);
    assert_status(&gosanja(root, &["validate", "map"]), 0);
    let text = cycles(root, &["map"]);
    assert!(text.starts_with("1 cycle with 2 of 3 files."), "{text}");
    assert!(text.contains("1 reference to a at b.ts:2\n"), "{text}");
    assert!(!text.contains("Not covered above"), "{text}");

    // A definition in two files belongs to neither. A Go package is no part of a cycle anyway.
    entities[2]["def"]["file"] = json!("c.ts");
    write_rows(&map, "entities", &entities);
    let text = cycles(root, &["map"]);
    assert!(text.starts_with("No cycle among 3 files."), "{text}");
    assert!(
        text.contains("from or to 3 files, such as a.ts (--all lists them)."),
        "{text}"
    );
    let mut package = whole;
    package[0]["kind"] = json!("go:package");
    package[0].as_object_mut().expect("entity").remove("def");
    package[0]["decls"] = json!([
        {"file":"a.ts", "name":[0, 0, 0, 1]},
        {"file":"c.ts", "name":[0, 0, 0, 1]},
    ]);
    write_rows(&map, "entities", &package);
    update_manifest(&map, |manifest| manifest["counts"]["entities"] = json!(3));
    assert_status(&gosanja(root, &["validate", "map"]), 0);
    let text = cycles(root, &["map"]);
    assert!(
        text.starts_with(
            "No cycle among 3 files. Tests count like other code. \
             References to go:package are left out.\n\nRead "
        ),
        "{text}"
    );
}

/// A copy of the checked-in map of three languages, one scope each.
fn languages(root: &Path, name: &str) -> PathBuf {
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/multi-language/expected");
    let map = root.join(name);
    fs::create_dir(&map).expect("snapshot directory");
    for entry in fs::read_dir(fixture).expect("fixture") {
        let entry = entry.expect("fixture file");
        fs::copy(entry.path(), map.join(entry.file_name())).expect("copy");
    }
    map
}

#[test]
fn every_part_of_the_snapshot_has_a_say_in_what_is_a_test() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let map = languages(root, "map");
    let mut files = read_rows(&map, "files");
    assert_eq!(files[2]["path"], "src/lib.rs");
    files[2]["test"] = json!("file");
    write_rows(&map, "files", &files);
    let mut gaps = read_rows(&map, "gaps");
    gaps.insert(
        0,
        json!({"gap":"document-outside-root", "layer":"base", "count":1, "scope":"rust@.",
               "src":"scip:rust-analyzer"}),
    );
    write_rows(&map, "gaps", &gaps);
    let count = json!(gaps.len());
    update_manifest(&map, |manifest| manifest["counts"]["gaps"] = count);
    // The gap is about both files of its scope, and one of them is a test.
    let text = cycles(root, &["map"]);
    assert!(
        text.starts_with("No cycle among 3 files. Tests are left out."),
        "{text}"
    );
    assert!(
        text.contains("every reference from or to src/views.rs. There"),
        "{text}"
    );

    let map = languages(root, "less");
    write_rows(&map, "files", &files);
    let mut syntax = read_rows(&map, "syntax");
    syntax.retain(|row| !row["key"].as_str().expect("key").contains(":go@nested:"));
    write_rows(&map, "syntax", &syntax);
    let count = json!(syntax.len());
    update_manifest(&map, |manifest| {
        assert_eq!(manifest["scopes"][1]["id"], "go@nested");
        manifest["scopes"][1]["layers"]["syntax"] = json!("not-requested");
        manifest["counts"]["syntax"] = count;
    });
    let text = cycles(root, &["less"]);
    assert!(
        text.starts_with("No cycle among 4 files. Tests count like other code."),
        "{text}"
    );
}

#[test]
fn a_reference_that_may_be_in_a_test_leaves_its_direction_open() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [
        ("a", "a/lib.rs"),
        ("more", "a/more.rs"),
        ("probe", "a/probe.rs"),
        ("b", "b/lib.rs"),
    ];
    let uses = vec![
        reference("a", "b", "a/lib.rs", &[1]),
        reference("b", "a", "b/lib.rs", &[1]),
        reference("more", "b", "a/more.rs", &[3]),
        reference("probe", "b", "a/probe.rs", &[3]),
    ];
    let map = snapshot(root, "map", &files, uses, &[]);
    // Nothing says whether one file is a test, and another one is.
    let unknown = json!({"gap":"skipped-file", "file":"a/more.rs", "layer":"build",
                         "code":"target-unknown", "src":"adapter:fixture/build"});
    mark(&map, &["a/probe.rs"], &[unknown]);
    assert_status(&gosanja(root, &["validate", "map"]), 0);
    let policy = modules(&["a", "b"], "exclude-tests = true\n");
    fs::write(root.join("gosanja.toml"), policy).expect("policy");
    let text = cycles(root, &["map", "--rule", "directions"]);
    assert!(
        text.contains(&format!(
            "    a -> b\n      1 reference to b at a/lib.rs:2\n{MORE}    \
             b -> a\n      1 reference to a at b/lib.rs:2\n\nNot covered above\n  \
             The snapshot does not settle every reference from or to 2 modules, such as a \
             (--all lists them). {LARGER}\n"
        )),
        "{text}"
    );
    let text = cycles(root, &["map", "--rule", "directions", "--all"]);
    assert!(
        text.contains(&format!(
            "from or to 2 modules. {LARGER}\n    a\n    b\n\nRead "
        )),
        "{text}"
    );
    let text = cycles(root, &["map"]);
    assert!(text.starts_with("1 cycle with 2 of 3 files."), "{text}");
    assert!(
        text.contains("from or to 2 files, such as a/more.rs (--all lists them). There"),
        "{text}"
    );
}

#[test]
fn packages_are_told_from_what_no_definition_answers() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), WORKSPACE).expect("policy");
    let files = [("alpha", "alpha/lib.rs"), ("beta", "beta/lib.rs")];
    let uses = vec![
        reference("alpha", "beta", "alpha/lib.rs", &[1]),
        reference("beta", "alpha", "beta/lib.rs", &[1]),
    ];
    let map = snapshot(root, "map", &files, uses, &[]);
    let text = cycles(root, &["map", "--rule", "workspace"]);
    assert!(
        text.starts_with(
            "1 cycle with 2 of 2 packages. Tests count like other code.\n\n2 packages with"
        ),
        "{text}"
    );
    assert!(!text.contains("Not covered above"), "{text}");

    let mut relations = read_rows(&map, "relations");
    let mut pending = reference("alpha", "beta", "alpha/lib.rs", &[3]);
    pending["to"] = json!("cargo:beta:pending().");
    relations.insert(1, pending);
    write_rows(&map, "relations", &relations);
    let external = json!({"key":"cargo:beta:pending().",
                          "symbol":"fixture cargo beta 1.0.0 pending().",
                          "package":{"manager":"cargo", "name":"beta", "version":"1.0.0"},
                          "src":"scip:fixture"});
    write_rows(&map, "externals", &[external]);
    update_manifest(&map, |manifest| {
        manifest["counts"]["externals"] = 1.into();
        manifest["counts"]["relations"] = relations.len().into();
    });
    assert_status(&gosanja(root, &["validate", "map"]), 0);
    let open = |text: &str| {
        text.contains("from or to 2 packages, such as alpha (--all lists them). There")
            && text.contains(&format!("at alpha/lib.rs:2\n{MORE}"))
            && text.contains("to alpha at beta/lib.rs:2\n\nNot covered above\n")
    };
    let text = cycles(root, &["map", "--rule", "workspace"]);
    assert!(open(&text), "{text}");
    // A rule that compares cycles asks the same question.
    let (modules, _) = WORKSPACE.split_once("[[rule]]").expect("a rule");
    let compared = format!(
        "{modules}[[rule]]\nname = \"workspace\"\nkind = \"no-cycle-regression\"\n\
         group-by = \"workspace-package\"\nnon-increasing = [\"nodes-in-cycles\"]\n"
    );
    fs::write(root.join("gosanja.toml"), compared).expect("policy");
    let text = cycles(root, &["map", "--rule", "workspace"]);
    assert!(open(&text), "{text}");

    // The same for a reference without a place.
    relations.remove(1);
    relations.insert(0, implements("alpha", "beta", &json!([])));
    write_rows(&map, "relations", &relations);
    let both = WORKSPACE.replace(
        "group-by = \"workspace-package\"",
        "group-by = \"workspace-package\"\nrelations = [\"ref\", \"implements\"]",
    );
    fs::write(root.join("gosanja.toml"), both).expect("policy");
    let text = cycles(root, &["map", "--rule", "workspace"]);
    assert!(open(&text), "{text}");
}

#[test]
fn a_scope_that_failed_to_index_leaves_the_others_their_answer() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let partial = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/multi-language/expected-partial");
    let text = cycles(root, &[path_text(&partial)]);
    let (text, _) = text.split_once("\nRead from ").expect("the last line");
    assert_eq!(
        text,
        "No cycle among 3 files. Tests are left out. \
             References to go:package and rust:module are left out.\n\n\
             Not covered above\n  The base layer of typescript@nested is missing.\n  \
             The snapshot can lack references from or to any file. \
             There can be a cycle that is not listed.\n"
    );
    let map = snapshot(root, "map", &[("a", "a.rs")], vec![], &[]);
    update_manifest(&map, |manifest| {
        manifest["scopes"][0]["layers"]["base"] = json!("failed");
    });
    let message = refused(root, &["map"]);
    assert_eq!(message, "gosanja: the snapshot has no base layer\n");
}

#[test]
fn the_policy_inside_a_bundle_can_be_asked() {
    let tmp = tempfile::tempdir().expect("scratch");
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/snapshot-structure-report");
    let bundle = fixture.join("example.gj");
    let policy = fs::read_to_string(fixture.join("gosanja.toml")).expect("policy");
    let name = policy
        .split_once("[[rule]]\nname = \"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .expect("a rule")
        .0;
    let args = [path_text(&bundle), "--rule", name];
    let stored = cycles(tmp.path(), &[&args[..], &["--snapshot-config"]].concat());
    let policy = fixture.join("gosanja.toml");
    let explicit = [&args[..], &["--config", path_text(&policy)]].concat();
    assert_eq!(stored, cycles(tmp.path(), &explicit));
}
