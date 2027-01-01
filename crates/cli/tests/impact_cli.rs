//! `gosanja impact`: what can depend on a definition, and what the answer leaves open.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fixture(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(path)
}

/// Runs in an empty directory with an empty environment.
fn gosanja(args: &[&str]) -> Output {
    let directory = tempfile::tempdir().expect("scratch");
    Command::new(env!("CARGO_BIN_EXE_gosanja"))
        .args(args)
        .current_dir(directory.path())
        .env_clear()
        .output()
        .expect("runs")
}

fn answer(snapshot: &Path, args: &[&str]) -> String {
    let snapshot = snapshot.to_str().expect("UTF-8");
    let output = gosanja(&[&["impact", snapshot], args].concat());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert_eq!(stderr, "");
    String::from_utf8(output.stdout).expect("UTF-8")
}

fn refusal(args: &[&str]) -> String {
    let output = gosanja(args);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout, b"");
    String::from_utf8(output.stderr).expect("UTF-8")
}

fn expected(fixture_name: &str) -> PathBuf {
    fixture(fixture_name).join("expected")
}

/// A fixture's snapshot with its sources, which the expected snapshots leave out.
fn with_sources(name: &str) -> tempfile::TempDir {
    let scratch = tempfile::tempdir().expect("scratch");
    let (indexed, snapshot) = (scratch.path().join("indexed"), scratch.path());
    let root = fixture(name);
    let index = root.join("index.scip");
    let paths = [&index, &root, &indexed].map(|path| path.to_str().expect("UTF-8"));
    let [index, root, out] = paths;
    let output = gosanja(&["index", "--scip", index, "--root", root, "--out", out]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    let is_source = |path: &Path| {
        let name = path.file_name().and_then(|name| name.to_str());
        name.is_some_and(|name| name.starts_with("source"))
    };
    for (from, sources) in [(&indexed, true), (&expected(name), false)] {
        for entry in fs::read_dir(from).expect("readable") {
            let path = entry.expect("entry").path();
            if is_source(&path) == sources && path.is_file() {
                fs::copy(&path, snapshot.join(path.file_name().expect("name"))).expect("copy");
            }
        }
    }
    fs::remove_dir_all(&indexed).expect("removed");
    scratch
}

/// A copy of a fixture's snapshot without the relations that `drop` picks.
fn less_relations(name: &str, drop: impl Fn(&str) -> bool) -> tempfile::TempDir {
    edited(&expected(name), "relations", |rows| {
        let kept: Vec<_> = rows.lines().filter(|row| !drop(row)).collect();
        kept.join("\n") + "\n"
    })
}

/// The part of an answer from the line that starts with `title` to the next empty line.
fn section<'a>(answer: &'a str, title: &str) -> &'a str {
    answer
        .split("\n\n")
        .find(|section| section.starts_with(title))
        .unwrap_or_else(|| panic!("no {title:?} in:\n{answer}"))
}

#[test]
fn a_call_through_a_trait_uses_the_implementation() {
    let answer = answer(&expected("rust-calls"), &["Square.area", "--depth", "2"]);
    let (answer, snapshot) = answer.split_once("\nRead from snapshot ").expect("source");
    assert_eq!(
        answer,
        "\
calls-lib/src/lib.rs:82  Square.Shape.area  rust:method
  implements Shape.area at calls-lib/src/lib.rs:76

Used at 1 line of 1 file
  calls-lib/src/lib.rs
    88  dyn_call  calls through Shape.area

1 definition of 1 file can depend on it through others, up to 2 steps away
  2 steps  1 definition of 1 file
    calls-lib/src/lib.rs:91  use_dyn

No test that reaches it is recorded.

Not covered above
  No use is recorded of 1 function that can depend on it: use_dyn at calls-lib/src/lib.rs:91. An entry point or a function for other code looks like this.
  The snapshot has no sources, so the name was not looked for in macros and strings.
  Syntax or build facts are incomplete in 2 files, such as calls-lib/src/bom.rs. Uses and test code there can be missing.
"
    );
    assert!(snapshot.starts_with("sha256:"), "{snapshot}");
}

#[test]
fn an_implementation_of_an_outside_trait_can_be_called_wherever_its_type_is() {
    let answer = answer(&expected("rust-calls"), &["Guard.drop", "--depth", "2"]);
    // Two outside packages can each have a trait of that name.
    assert!(
        answer.contains(
            "\n  implements Drop from cargo:core:lib/ops/drop, as do 3 other definitions\n"
        ),
        "{answer}"
    );
    assert_eq!(section(&answer, "No use is"), "No use is recorded.");
    let further = section(&answer, "12 definitions of 1 file can depend on it");
    assert!(further.contains("  calls-lib/src/drops.rs:23  drop_at_end\n"));
    assert!(answer.contains(
        "Code outside the snapshot can call Guard.Drop.drop as Drop from cargo:core:lib/ops/drop. Each use of its type counts as 2 steps away."
    ));
}

#[test]
fn tests_are_listed_apart_with_the_nearest_first() {
    let answer = answer(&expected("go-flow"), &["Promoted", "Double"]);
    assert_eq!(
        section(&answer, "Used at"),
        "\
Used at 1 line of 1 file
  flow.go
    62  Flow  calls Double"
    );
    assert_eq!(
        section(&answer, "Tests in"),
        "\
Tests in 2 files can reach it
  external_test.go  1 step
  flow_test.go  2 steps"
    );
    assert!(answer.contains("The snapshot leaves out 3 files, such as cgo.go, for another build."));
}

/// A copy of a snapshot with one of its tables edited.
fn edited(snapshot: &Path, table: &str, edit: impl Fn(&str) -> String) -> tempfile::TempDir {
    let scratch = tempfile::tempdir().expect("scratch");
    for entry in fs::read_dir(snapshot).expect("readable") {
        let path = entry.expect("entry").path();
        fs::copy(&path, scratch.path().join(path.file_name().expect("name"))).expect("copy");
    }
    let path = scratch.path().join(format!("{table}.jsonl"));
    let rows = fs::read_to_string(&path).expect("rows");
    let edited = edit(&rows);
    assert_ne!(rows, edited);
    fs::write(&path, &edited).expect("written");
    let manifest = scratch.path().join("manifest.json");
    let count = |rows: &str| format!(r#""{table}":{}"#, rows.lines().count());
    let text = fs::read_to_string(&manifest).expect("manifest");
    fs::write(&manifest, text.replace(&count(&rows), &count(&edited))).expect("written");
    scratch
}

#[test]
fn an_answer_says_where_test_code_can_be_unknown() {
    let whole = answer(&expected("go-flow"), &["meter.Gauge"]);
    assert!(!whole.contains("test code"), "{whole}");

    let bare = answer(&expected("rust-basic"), &["views.badge"]);
    assert_eq!(
        section(&bare, "No test"),
        "No test that reaches it is recorded."
    );
    assert!(bare.contains(
        "\n  The snapshot has no build and no syntax layer, so not all test code is known.\n"
    ));

    // One file has a byte order mark, and no target of another one is known.
    let partly = answer(&expected("rust-calls"), &["Square.Shape.area"]);
    assert!(partly.contains(
        "\n  Syntax or build facts are incomplete in 2 files, such as calls-lib/src/bom.rs. Uses and test code there can be missing.\n"
    ));
}

#[test]
fn what_the_adapter_reported_is_told() {
    let reported = edited(&expected("rust-calls"), "gaps", |rows| {
        let row = concat!(
            r#"{"gap":"layer-diagnostic","layer":"build","scope":".","code":"targets-not-compiled","src":"adapter:rust/build"}"#,
            "\n"
        );
        format!("{row}{rows}")
    });
    let answer = answer(reported.path(), &["Square.Shape.area"]);
    assert!(
        answer.contains("\n  The adapter reported: targets-not-compiled\n"),
        "{answer}"
    );
}

#[test]
fn a_scope_that_lacks_facts_is_named() {
    let partial = fixture("multi-language/expected-partial");
    let reported = edited(&partial, "gaps", |rows| {
        let row = r#"{"gap":"layer-diagnostic","layer":"build","scope":"go@nested","code":"packages-incomplete","src":"adapter:go/build"}"#;
        let mut rows: Vec<_> = rows.lines().chain([row]).collect();
        rows.sort_unstable();
        rows.join("\n") + "\n"
    });
    let answer = answer(reported.path(), &["views.badge"]);
    for line in [
        "The adapter reported for the scope go@nested: packages-incomplete",
        "The scope typescript@nested was not indexed.",
    ] {
        assert!(answer.contains(&format!("\n  {line}\n")), "{answer}");
    }
}

#[test]
fn counts_of_any_size_add_up() {
    let many = edited(&expected("rust-calls"), "gaps", |rows| {
        let row = |file, count: u64| {
            format!(
                r#"{{"gap":"unattributed-references","file":"calls-lib/src/{file}.rs","count":{count},"src":"core:reference-in-body"}}"#
            )
        };
        format!("{rows}{}\n{}\n", row("bom", u64::MAX), row("lib", 1))
    });
    let answer = answer(many.path(), &["Square.Shape.area"]);
    assert!(
        answer.contains("References that belong to no definition: 18446744073709551616"),
        "{answer}"
    );
}

#[test]
fn a_file_stands_for_its_definitions_and_its_code_outside_them() {
    let answer = answer(&expected("go-flow"), &["./flow.go"]);
    assert!(answer.starts_with("flow.go  the whole file\nflow.go:9  Count  go:type-alias\n"));
    assert!(answer.contains("\nand 4 more definitions (--all lists them)\n"));
    let used = section(&answer, "Used at");
    assert!(!used.contains("flow.go\n"), "{used}");
    assert!(used.contains("    7  Circle.Score  implements Shape.Score\n"));

    let answer = self::answer(&expected("rust-calls"), &["calls-lib/src/drops.rs"]);
    assert!(
        answer.contains("\nOnly imported in calls-lib/src/lib.rs\n"),
        "{answer}"
    );
}

#[test]
fn a_file_is_reached_by_its_own_tests_and_by_those_that_import_it() {
    let own = answer(
        &expected("rust-flow"),
        &["kit/src/function_items.rs", "--all"],
    );
    assert_eq!(
        section(&own, "No use"),
        "No use elsewhere is recorded.\nOnly imported in kit/src/lib.rs"
    );
    assert_eq!(
        section(&own, "Tests in"),
        "\
Tests in 1 file can reach it
  kit/src/function_items.rs  part of what was asked about"
    );

    let without_definitions = answer(&expected("ts-flow"), &["src/__tests__/imports.cjs"]);
    assert_eq!(
        section(&without_definitions, "Tests in"),
        "\
Tests in 1 file can reach it
  src/__tests__/imports.cjs  part of what was asked about"
    );

    // Two test files import it, and here nothing in them uses what it defines.
    let unused = less_relations("ts-flow", |row| {
        let user = row.split(r#"","to":""#).next().unwrap_or_default();
        let to_member = row.contains(r#""to":"npm:ts-flow:src/`shapes.ts`/"#)
            && !row.contains(r#""to":"npm:ts-flow:src/`shapes.ts`/","#);
        (user.contains("`imports.test.ts`/") || user.contains("`require.spec.cts`/"))
            && (to_member || !user.ends_with("`/"))
    });
    let imported = answer(unused.path(), &["src/shapes.ts"]);
    assert_eq!(
        section(&imported, "Tests in"),
        "\
Tests in 2 files can reach it
  src/imports.test.ts  1 step
  src/require.spec.cts  1 step"
    );
    let used = section(&imported, "Used at");
    assert!(used.ends_with("\n    90  flow  uses shapes.ts"), "{used}");
    assert!(!used.contains("through shapes.ts"), "{used}");
}

/// `flow` keeps the module that `import()` returns, and could take any export from it.
#[test]
fn a_module_used_as_a_value_reaches_what_it_exports() {
    let answer = answer(&expected("ts-flow"), &["Base"]);
    let used = section(&answer, "Used at");
    assert!(
        used.contains("    90  flow  uses Base through shapes.ts\n"),
        "{used}"
    );
    // `shapes.counter` names the member behind the module.
    assert!(!answer.contains("current"), "{answer}");
}

/// The answer for `BUILD` of `ts-flow` where `Badge.svelte` uses it outside its definitions,
/// other code renders `Badge`, and `added` holds more references: from, to, roles and site.
fn answer_with_components(added: &[[&str; 4]]) -> String {
    let rendered = [
        [
            "Badge.svelte`/",
            "shapes.ts`/BUILD.",
            "",
            r#""src/Badge.svelte",3,0,3,5"#,
        ],
        [
            "view.tsx`/",
            "Badge.svelte`/",
            r#""import""#,
            r#""src/view.tsx",0,0,0,5"#,
        ],
        // `<Badge text=... />`, with the name of a property right behind the tag.
        [
            "view.tsx`/",
            "Badge.svelte`/",
            r#""render""#,
            r#""src/view.tsx",1,1,1,6"#,
        ],
        [
            "view.tsx`/",
            "Badge.svelte`/Props#text.",
            "",
            r#""src/view.tsx",1,7,1,11"#,
        ],
        [
            "view.tsx`/Twin().",
            "Badge.svelte`/",
            r#""render""#,
            r#""src/view.tsx",12,1,12,6"#,
        ],
    ];
    let added = rendered.iter().chain(added).map(|[from, to, roles, site]| {
        format!(
            r#"{{"from":"npm:ts-flow:src/`{from}","to":"npm:ts-flow:src/`{to}","rel":"ref","roles":[{roles}],"sites":[[{site}]],"src":"core:reference-in-body"}}"#
        )
    });
    let added: Vec<_> = added.collect();
    let snapshot = edited(&expected("ts-flow"), "relations", |rows| {
        let taken = r#"/loadShapes.","to":"npm:ts-flow:src/`shapes.ts`/""#;
        let kept = rows.lines().filter(|row| !row.contains(taken));
        let mut rows: Vec<_> = kept.chain(added.iter().map(String::as_str)).collect();
        rows.sort_by_cached_key(|row| {
            let row: serde_json::Value = serde_json::from_str(row).expect("JSON");
            ["from", "rel", "to", "roles"].map(|field| row[field].to_string())
        });
        rows.join("\n") + "\n"
    });
    answer(snapshot.path(), &["BUILD", "--depth", "9"])
}

/// A file whose code outside its definitions uses the target can be used as a value itself, as a
/// component is by its tag.
#[test]
fn code_outside_definitions_is_followed_where_its_file_is_a_value() {
    let answer = answer_with_components(&[
        [
            "widget.jsx`/label().",
            "view.tsx`/",
            "",
            r#""src/widget.jsx",1,0,1,5"#,
        ],
        // An import alone does not take the file as a value.
        [
            "legacy.js`/",
            "Badge.svelte`/",
            r#""import""#,
            r#""src/legacy.js",0,0,0,5"#,
        ],
    ]);
    assert_eq!(
        section(&answer, "4 definitions"),
        "\
4 definitions of 2 files and code outside definitions in 1 file can depend on it through others, up to 4 steps away
  2 steps  1 definition of 1 file, code outside definitions in 1 file
    src/view.tsx:15  Twin
    src/view.tsx  outside every definition
  3 steps  2 definitions of 2 files
    src/view.tsx:19  TwinView
    src/widget.jsx:7  label
  4 steps  1 definition of 1 file
    src/widget.jsx:3  Widget",
        "{answer}"
    );
    assert!(
        answer.contains("\nNo test that reaches it is recorded.\n"),
        "{answer}"
    );
    assert!(!answer.contains("legacy.js"), "{answer}");
}

/// A test can keep a component for others, and a test that takes that one as a value reaches
/// what it renders. An import alone does not tell what the test uses of a file.
#[test]
fn a_test_reaches_what_the_component_of_another_test_renders() {
    let harness = [
        "require.spec.cts`/",
        "Badge.svelte`/",
        r#""render""#,
        r#""src/require.spec.cts",0,1,0,6"#,
    ];
    let taken = |roles, site| ["imports.test.ts`/", "require.spec.cts`/", roles, site];
    let import = taken(r#""import""#, r#""src/imports.test.ts",7,0,7,5"#);
    let value = taken("", r#""src/imports.test.ts",8,0,8,5"#);
    let tests = |added: &[_]| {
        let answer = answer_with_components(added);
        section(&answer, "Tests in").to_owned()
    };
    assert_eq!(
        tests(&[harness, import]),
        "Tests in 1 file can reach it\n  src/require.spec.cts  2 steps"
    );
    assert_eq!(
        tests(&[harness, import, value]),
        "Tests in 2 files can reach it\n  src/require.spec.cts  2 steps\n  src/imports.test.ts  3 steps"
    );
}

/// Other code in place of `shapes.counter`, all in the test file that imports `shapes`.
#[test]
fn a_name_behind_a_module_is_a_member_only_if_the_module_has_it() {
    let reaches = |changes: &[(&str, &str)]| {
        let snapshot = edited(&expected("ts-flow"), "relations", |rows| {
            // This takes the module as a value as it is.
            let import = r#"/loadShapes.","to":"npm:ts-flow:src/`shapes.ts`/""#;
            let rows = rows.lines().filter(|row| !row.contains(import));
            let rows = rows.collect::<Vec<_>>().join("\n") + "\n";
            changes.iter().fold(rows, |rows, (from, to)| {
                assert_eq!(rows.matches(from).count(), 1, "{from}");
                rows.replace(from, to)
            })
        });
        // Nothing else in the test file reaches it.
        answer(snapshot.path(), &["BUILD"]).contains("Tests in 1 file")
    };
    let member = r#"/current.","to":"npm:ts-flow:src/`shapes.ts`/counter.""#;
    assert!(!reaches(&[]));
    assert!(
        reaches(&[(
            member,
            r#"/current.","to":"npm:ts-flow:src/`widget.jsx`/label().""#
        )]),
        "shapes[label]"
    );
    assert!(
        reaches(&[
            (
                "10,23,10,29]",
                r#"10,23,10,29],["src/imports.test.ts",10,30,10,36]"#
            ),
            ("10,30,10,37]", "10,37,10,44]"),
        ]),
        "shapes[shapes.counter]"
    );
    assert!(
        reaches(&[("7,7,7,20]", r#"7,7,7,20],["src/imports.test.ts",9,0,9,6]"#)]),
        "shapes[name] outside every definition"
    );
    assert!(
        !reaches(&[("1,24,1,37]", "1,24,1,30]")]),
        "a path as long as the name it is imported under"
    );
    assert!(
        !reaches(&[("1,24,1,37]", "2,5,2,11]")]),
        "such a path on the line below the name"
    );
    assert!(
        reaches(&[(
            "1,24,1,37]",
            r#"1,24,1,37],["src/imports.test.ts",1,39,1,45]"#
        )]),
        "shapes[name] on the line of the import"
    );
    assert!(
        !reaches(&[("2,27,2,40]", "2,27,2,33]")]),
        "such a path behind the name of a definition"
    );
    let import = r#"{"from":"npm:ts-flow:src/`imports.test.ts`/","to":"npm:ts-flow:src/`shapes.ts`/","rel":"ref","roles":["import"]"#;
    let path = r#"{"from":"npm:ts-flow:src/`imports.test.ts`/","to":"npm:ts-flow:src/`flow.ts`/","rel":"ref","roles":[],"sites":[["src/imports.test.ts",1,24,1,37]],"src":"core:reference-in-body"}"#;
    assert!(
        reaches(&[
            ("1,24,1,37]", "1,39,1,45]"),
            (import, &format!("{path}\n{import}")),
        ]),
        "shapes[name] after an import from a module that passes shapes on"
    );
}

#[test]
fn a_column_that_no_file_has_is_read() {
    let far = edited(&expected("ts-flow"), "relations", |rows| {
        let end = format!(r#"["src/imports.test.ts",10,23,10,{}]"#, u32::MAX);
        rows.replace(r#"["src/imports.test.ts",10,23,10,29]"#, &end)
    });
    answer(far.path(), &["Base"]);
}

#[test]
fn what_uses_a_subclass_can_depend_on_its_base_class() {
    // Without the calls of its constructor and members and the uses of the whole module.
    let snapshot = less_relations("ts-flow", |row| {
        row.contains(r#""to":"npm:ts-flow:src/`shapes.ts`/Base#"#) && !row.contains(r#"/Base#","#)
            || !row.contains(r#"`/","to":"npm:ts-flow:src/`shapes.ts`/","#)
                && row.contains(r#""to":"npm:ts-flow:src/`shapes.ts`/","#)
    });
    let answer = answer(snapshot.path(), &["Base"]);
    assert!(
        answer.contains("\n    52  Gauge  implements Base\n"),
        "{answer}"
    );
    assert_eq!(
        section(&answer, "Tests in"),
        "Tests in 1 file can reach it\n  src/imports.test.ts  2 steps"
    );
}

#[test]
fn a_definition_in_a_function_changes_the_function() {
    let answer = answer(&expected("rust-flow"), &["kit/src/function_items.rs:2"]);
    assert!(answer.starts_with(
        "\
kit/src/function_items.rs:2  narrow.LIMIT  rust:constant
  inside narrow at kit/src/function_items.rs:1
"
    ));
    assert_eq!(
        section(&answer, "Tests in"),
        "Tests in 1 file can reach it\n  kit/src/function_items.rs  1 step"
    );
}

#[test]
fn everything_in_a_test_module_is_a_test() {
    let unmarked = edited(&expected("rust-flow"), "entities", |rows| {
        let rows = rows.lines().map(|row| {
            if row.contains("/tests/narrow_limit()") {
                row.replace(r#""test":"cfg","#, "")
            } else {
                row.to_owned()
            }
        });
        rows.collect::<Vec<_>>().join("\n") + "\n"
    });
    let answer = answer(unmarked.path(), &["narrow"]);
    assert!(
        answer.contains("\nNo use is recorded outside tests.\n"),
        "{answer}"
    );
    assert_eq!(
        section(&answer, "Tests in"),
        "Tests in 1 file can reach it\n  kit/src/function_items.rs  1 step"
    );
}

#[test]
fn a_line_means_the_innermost_definition_around_it() {
    for (place, name) in [
        ("src/shapes.ts:72", "Gauge.area"),
        ("src/shapes.ts:72:5", "Gauge.area"),
        ("src/shapes.ts:52", "Gauge"),
    ] {
        let answer = answer(&expected("ts-flow"), &[place]);
        let first = answer.lines().next().expect("a line");
        assert_eq!(first.split("  ").nth(1), Some(name), "{place}: {answer}");
    }
}

#[test]
fn a_name_can_carry_the_names_around_it() {
    for (name, meant) in [
        ("Shape::area", "Shape.area"),
        ("Square.area", "Square.Shape.area"),
        ("lib/Square#area()", "Square.Shape.area"),
        ("cargo:calls-lib:lib/Shape#area().", "Shape.area"),
        // An implementation block is written with the arguments of its type.
        ("Slot.run", "Slot<u8>.run"),
        ("Slot<u8>::run", "Slot<u8>.run"),
        ("Meters.Add.add", "Meters.Add<Self>.add"),
    ] {
        let answer = answer(&expected("rust-calls"), &[name]);
        let first = answer.lines().next().expect("a line");
        assert_eq!(first.split("  ").nth(1), Some(meant), "{name}: {answer}");
    }
}

#[test]
fn a_definition_used_in_many_lines_is_counted_by_file() {
    let snapshot = expected("rust-calls");
    let short = answer(&snapshot, &["leaf"]);
    assert_eq!(
        section(&short, "Used at"),
        "\
Used at 57 lines of 4 files
  calls-app/src/bin/extra.rs  1 line
  calls-lib/src/lib.rs  54 lines
  calls-lib/src/mounted.rs  1 line
  calls-lib/src/plain.rs  1 line
  --all lists the lines"
    );
    let all = answer(&snapshot, &["leaf", "--all"]);
    let all = section(&all, "Used at 57 lines");
    assert!(all.contains("\n    17  direct  calls\n"), "{all}");
    assert!(!all.contains("--all"));
}

#[test]
fn a_private_name_keeps_its_sign() {
    // Another field of the class has the name without the sign.
    let snapshot = edited(&expected("ts-flow"), "entities", |rows| {
        assert_eq!(rows.matches(r#""name":"unit""#).count(), 1);
        rows.replace(r#""name":"unit""#, r#""name":"secret""#)
    });
    for (name, called) in [
        ("Gauge.#secret", "Gauge.#secret"),
        ("Gauge##secret", "Gauge.#secret"),
        ("#secret", "Gauge.#secret"),
        ("Gauge.secret", "Gauge.secret"),
        ("Gauge.constructor", "Gauge.<constructor>"),
        ("Gauge#secret", "Gauge.secret"),
    ] {
        let answer = answer(snapshot.path(), &[name]);
        let first = answer.lines().next().expect("a line");
        assert!(first.contains(&format!("  {called}  ")), "{name}: {first}");
    }
}

#[test]
fn a_name_in_text_that_no_use_explains_is_told() {
    // Macros write the first name in strings that become code. A comment has the second.
    for (fixture, name, told) in [
        (
            "rust-calls",
            "proxy_helper",
            "The word proxy_helper is in text that the snapshot could not read: calls-derive/src/lib.rs:30, ",
        ),
        (
            "go-flow",
            "Loader",
            "The word Loader is also in 1 line that no recorded use explains, such as comments, strings and local names: flow.go:22\n",
        ),
    ] {
        let snapshot = with_sources(fixture);
        let answer = answer(snapshot.path(), &[name]);
        assert!(answer.contains(told), "{answer}");
        assert!(!answer.contains("has no sources"), "{answer}");
    }
    // The source has the name of a getter without the mark that the snapshot gives it.
    let sources = with_sources("ts-flow");
    let snapshot = edited(sources.path(), "entities", |rows| {
        assert_eq!(rows.matches(r#""name":"<get>double""#).count(), 1);
        rows.replace(r#""name":"<get>double""#, r#""name":"<get>gauge""#)
    });
    let answer = answer(snapshot.path(), &["Gauge.gauge"]);
    let told = "The word gauge is also in 3 lines that no recorded use explains, such as comments, strings and local names: src/shapes.ts:51, src/shapes.ts:55, src/shapes.ts:56\n";
    assert!(answer.contains(told), "{answer}");
}

#[test]
fn a_name_has_to_mean_one_definition() {
    let snapshot = expected("ts-flow");
    let snapshot = snapshot.to_str().expect("UTF-8");
    assert_eq!(
        refusal(&["impact", snapshot, "area"]),
        "\
gosanja: 3 definitions are called area. Name one by its file and line:
  src/shapes.ts:16  Shape.area
  src/shapes.ts:48  Base.area
  src/shapes.ts:71  Gauge.area
"
    );
    assert_eq!(
        refusal(&["impact", snapshot, "Flow.area"]),
        "\
gosanja: the snapshot has no definition or file called Flow.area. These are called area:
  src/shapes.ts:16  Shape.area
  src/shapes.ts:48  Base.area
  src/shapes.ts:71  Gauge.area
"
    );
    assert_eq!(
        refusal(&["impact", snapshot, "Gauge.double"]),
        "\
gosanja: 2 definitions are called Gauge.double. Name one by its file and line:
  src/shapes.ts:75  Gauge.<get>double
  src/shapes.ts:79  Gauge.<set>double
"
    );
    for (name, called) in [("Gauge.#unit", "unit"), ("Gauge.secret", "#secret")] {
        let refused = refusal(&["impact", snapshot, name]);
        let told = format!("called {name}. These are called {called}:\n  src/shapes.ts:");
        assert!(refused.contains(&told), "{refused}");
    }
    // Those with a name around them that was asked for come first, and the list has an end.
    let many = edited(&expected("rust-calls"), "entities", |rows| {
        rows.replace(r#""name":"go""#, r#""name":"run""#)
    });
    let many = many.path().to_str().expect("UTF-8");
    let refused = refusal(&["impact", many, "Slot<u16>::run"]);
    let lines: Vec<_> = refused.lines().collect();
    assert!(lines[1].ends_with("  Slot<u8>.run"), "{refused}");
    assert_eq!(
        lines.last().map(|line| line.trim_start()),
        Some("and 6 more")
    );
    // A block for one type argument, and one for a type of that name without any.
    let twice = edited(&expected("rust-calls"), "entities", |rows| {
        let named = r#"lib/impl#[`Wrapper<i16>`]","role":"container","name":"Wrapper<i16>""#;
        assert_eq!(rows.matches(named).count(), 1);
        rows.replace(named, &named.replace(r#""Wrapper<i16>""#, r#""Slot""#))
            .replace(r#""name":"concrete""#, r#""name":"run""#)
    });
    let twice = twice.path().to_str().expect("UTF-8");
    let refused = refusal(&["impact", twice, "Slot.run"]);
    assert!(
        refused.contains("  Slot.run\n") && refused.contains("Slot<u8>.run\n"),
        "{refused}"
    );
    for (target, why) in [
        ("missing", "no definition or file called missing"),
        ("src/flow.ts:0", "the first line of a file is line 1"),
        ("src/flow.ts:9000", "no definition of the snapshot is at"),
        ("src/missing.ts:3", "no definition or file called"),
        (
            "src/",
            "src is a directory. Name files or definitions of it",
        ),
        (
            "shapes.ts",
            "shapes.ts is a module or package. Name its files, such as src/shapes.ts",
        ),
    ] {
        let refusal = refusal(&["impact", snapshot, target]);
        assert!(refusal.contains(why), "{target}: {refusal}");
    }
}

#[test]
fn usage_is_checked_before_the_snapshot() {
    for args in [
        &["impact"][..],
        &["impact", "missing"],
        &["impact", "missing", "name", "--depth", "0"],
        &["impact", "missing", "name", "--depth", "far"],
    ] {
        assert!(refusal(args).contains("usage:"), "{args:?}");
    }
    let output = gosanja(&["impact", "missing", "name"]);
    assert_eq!(output.status.code(), Some(3));
}

#[test]
fn an_unobserved_source_does_not_imply_another_build() {
    let snapshot = expected("ts-flow");
    let file = "extra/only-imported.ts";
    let message = refusal(&["impact", snapshot.to_str().unwrap(), file]);
    assert!(
        message.contains("this index did not account for extra/only-imported.ts"),
        "{message}"
    );
    assert!(!message.contains("another build"));
}

#[test]
fn a_missing_source_location_uses_the_most_specific_skip() {
    let original = expected("ts-flow");
    let location = "./extra/only-imported.ts:10:2";
    let message = refusal(&["impact", original.to_str().unwrap(), location]);
    assert!(
        message.contains("this index did not account for extra/only-imported.ts"),
        "{message}"
    );
    let both = edited(&original, "gaps", |rows| {
        let skip = |code: &str| {
            format!(
                r#"{{"gap":"skipped-file","file":"extra/only-imported.ts","layer":"base","code":"{code}""#
            )
        };
        let unobserved = skip("unobserved-source");
        let specific = format!(
            r#"{},"src":"adapter:typescript/base"}}"#,
            skip("source-not-utf8")
        );
        rows.replace(&unobserved, &format!("{specific}\n{unobserved}"))
    });
    let message = refusal(&[
        "impact",
        both.path().to_str().unwrap(),
        "extra/only-imported.ts",
    ]);
    assert!(message.contains("source-not-utf8"), "{message}");
}

fn context(name: &str, args: &[&str]) -> String {
    let snapshot = fixture(name);
    let output = gosanja(&[&["context", snapshot.to_str().expect("UTF-8")], args].concat());

    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stderr, b"");
    String::from_utf8(output.stdout).expect("UTF-8")
}

#[test]
fn context_traces_a_file_from_its_user_to_the_work_it_delegates() {
    let text = context("snapshot-bundle/example.gj", &["src/views.rs"]);
    let paths = section(&text, "Paths to read");
    assert!(paths.contains("render → empty"), "{text}");
    let incoming = section(&text, "Into the selection");
    assert!(
        incoming.contains("src/lib.rs:5") && incoming.contains("render at src/views.rs:3"),
        "{text}"
    );
    let inside = section(&text, "Within the selection");
    assert!(
        inside.contains("render at src/views.rs:5 references empty at src/views.rs:11"),
        "{text}"
    );
    assert!(!text.contains(" calls "), "{text}");
    assert!(text.contains("not execution order"));
    let both = context(
        "snapshot-bundle/example.gj",
        &["src/views.rs", "src/lib.rs"],
    );
    assert!(section(&both, "Within the selection").contains("src/lib.rs:5"));
    assert!(!section(&both, "Into the selection").contains("src/lib.rs:5"));
}

#[test]
fn context_follows_an_exact_definition_and_distinguishes_calls_from_references() {
    let text = context("go-flow/expected", &["flow.go:62", "--all"]);
    assert!(
        section(&text, "Out of the selection").contains("Flow at flow.go:62 calls Double at "),
        "{text}"
    );
    assert_eq!(text, context("go-flow/expected", &["flow.go:62", "--all"]));
    assert!(!text.contains("references Double at"));
    let snapshot = expected("go-flow");
    let path = snapshot.to_str().expect("UTF-8");
    assert!(refusal(&["context", path, "absent.go"]).contains("absent.go"));
    assert!(refusal(&["context", path]).contains("context"));
}

#[test]
fn context_leads_with_the_attached_modules_or_their_folders_and_compacts_repeated_uses() {
    let attached = context("snapshot-structure-report/example.gj", &["src/views.rs"]);
    assert!(
        attached.starts_with("Related parts · rendering"),
        "{attached}"
    );
    assert!(
        attached.contains("module entry → module views"),
        "{attached}"
    );
    assert!(attached.contains("Calls the renderer."), "{attached}");
    let plain = context("snapshot-bundle/example.gj", &["src/views.rs"]);
    assert!(plain.starts_with("Related parts · folders"));
    assert!(plain.contains("folder src/"), "{plain}");
    assert!(plain.contains("file src/lib.rs → folder src/"), "{plain}");
    let all = context("go-flow/expected", &["flow.go", "--all"]);
    assert_eq!(
        section(&all, "Within the selection")
            .lines()
            .filter(|line| line.contains("Flow at ") && line.contains("calls seed at "))
            .count(),
        8
    );
    let file = context("go-flow/expected", &["flow.go"]);
    let internal = section(&file, "Within the selection");
    assert_eq!(
        internal
            .lines()
            .filter(|line| line.contains("Flow at ") && line.contains("calls seed at "))
            .count(),
        1,
        "{internal}"
    );
    assert!(internal.contains("8 use lines"), "{internal}");
}
