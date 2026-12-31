//! Rules without a pattern of their own take test code from the snapshot's marks.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::support::{
    CYCLES, FILES, WORKSPACE, assert_status, check, gosanja, mark, path_text, read_rows, reference,
    snapshot, update_manifest, write_rows,
};

const DIRECTIONS: &str = r#"
format-version = 1
[scope]
include = ["."]
[[module]]
name = "alpha"
paths = ["alpha/"]
[[module]]
name = "beta"
paths = ["beta/"]
[[module]]
name = "gamma"
paths = ["gamma/"]
[[rule]]
name = "directions"
kind = "allowed-dependencies"
group-by = "module"
exclude-tests = true
allowed = []
"#;

fn expected(fixture: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(fixture)
        .join("expected")
}

fn by_file(settings: &str, allowed: &[(&str, &str, &str)]) -> String {
    let allowed: Vec<_> = allowed
        .iter()
        .map(|(from, to, scope)| format!("{{ from = {from:?}, to = {to:?}{scope} }}"))
        .collect();
    format!(
        "format-version = 1\n[scope]\ninclude = [\".\"]\nexclude = [\"src/Broken.svelte\"]\n\
         selected-builds-only = true\n\
         [[rule]]\nname = \"files\"\nkind = \"allowed-dependencies\"\ngroup-by = \"file\"\n\
         target-placement = \"direct-definition\"\n{settings}\nallowed = [{}]\n",
        allowed.join(", ")
    )
}

fn valid(root: &Path, dir: &Path) {
    assert_status(&gosanja(root, &["validate", path_text(dir)]), 0);
}

fn skipped(layer: &str, code: &str, file: &str) -> Value {
    json!({"gap":"skipped-file", "file":file, "layer":layer, "code":code,
           "src":format!("adapter:fixture/{layer}")})
}

#[test]
fn marked_test_files_are_test_code_in_each_language() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let only_test = r#", scope = "test""#;
    let go = [
        ("flow.go", "meter/meter.go", ""),
        ("tagged.go", "flow.go", ""),
        ("zz_generated.go", "flow.go", ""),
    ];
    let go_tests = [
        ("external_test.go", "flow.go", only_test),
        ("external_test.go", "meter/meter.go", only_test),
        ("flow_test.go", "flow.go", only_test),
        ("flow_test.go", "tagged.go", only_test),
        ("flow_test.go", "zz_generated.go", only_test),
    ];
    let typescript = [
        ("src/flow.ts", "packages/lib/src/index.ts", ""),
        ("src/flow.ts", "src/legacy.js", ""),
        ("src/flow.ts", "src/shapes.ts", ""),
        ("src/view.tsx", "src/flow.ts", ""),
        ("src/widget.jsx", "src/view.tsx", ""),
    ];
    let typescript_tests = [
        ("src/__tests__/imports.cjs", "src/commonjs.cjs", only_test),
        ("src/imports.test.ts", "src/shapes.ts", only_test),
        ("src/require.spec.cts", "src/shapes.ts", only_test),
    ];
    for (fixture, production, tests) in [
        ("go-flow", &go[..], &go_tests[..]),
        ("ts-flow", &typescript, &typescript_tests),
    ] {
        let current = expected(fixture);
        let policy = |text: String| fs::write(root.join("gosanja.toml"), text).expect("policy");

        policy(by_file("exclude-tests = true", production));
        let report = check(root, &current, None, 0);
        assert_eq!(report["rules"][0]["observed"], Value::Null);
        assert_eq!(report["rules"][0]["test-entity-and-ancestors"], true);
        assert!(report["rules"][0].get("test-file-paths").is_none());

        policy(by_file("exclude-tests = true", &production[1..]));
        let report = check(root, &current, None, 1);
        assert_eq!(report["rules"][0]["violations"][0]["from"], production[0].0);

        let all = [production, tests].concat();
        policy(by_file("", &all));
        check(root, &current, None, 0);

        // A permission for tests covers no production reference.
        let mut narrowed = all.clone();
        narrowed[0].2 = only_test;
        policy(by_file("", &narrowed));
        let report = check(root, &current, None, 1);
        assert_eq!(report["rules"][0]["violations"][0]["scope"], "production");
    }
}

#[test]
fn a_production_file_may_name_a_marked_test_module() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let production = [
        ("build.rs", "build_m.rs", ""),
        ("src/a.rs", "src/a/child.rs", ""),
        ("src/lib.rs", "src/a.rs", ""),
        ("src/lib.rs", "src/opt.rs", ""),
        ("src/lib.rs", "src/shared.rs", ""),
        ("src/main.rs", "src/shared.rs", ""),
    ];
    // `#[cfg(test)] mod tests;` in lib.rs refers to tests.rs.
    fs::write(
        root.join("gosanja.toml"),
        by_file("exclude-tests = true", &production),
    )
    .expect("policy");
    check(root, &expected("rust-targets"), None, 0);
}

#[test]
fn a_declared_pattern_replaces_the_marks() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(
        root.join("gosanja.toml"),
        by_file(
            "exclude-tests = true\ntest-site-pattern = '^external'",
            &[
                ("flow.go", "meter/meter.go", ""),
                ("tagged.go", "flow.go", ""),
                ("zz_generated.go", "flow.go", ""),
            ],
        ),
    )
    .expect("policy");
    let report = check(root, &expected("go-flow"), None, 1);
    let rule = &report["rules"][0];
    assert_eq!(rule["test-file-paths"], json!(["external_test.go"]));
    assert_eq!(rule["test-entity-and-ancestors"], false);
    assert!(
        rule["violations"]
            .as_array()
            .expect("violations")
            .iter()
            .all(|row| row["from"] == "flow_test.go")
    );
    // An attribute describes the tests of the rule as well.
    fs::write(
        root.join("gosanja.toml"),
        by_file("exclude-tests = true\ntest-attribute-pattern = 'none'", &[]),
    )
    .expect("policy");
    let report = check(root, &expected("go-flow"), None, 1);
    let violations = report["rules"][0]["violations"].as_array();
    let mut from = violations
        .expect("violations")
        .iter()
        .map(|row| &row["from"]);
    assert!(from.any(|from| from == "flow_test.go"));
}

#[test]
fn a_definition_in_test_files_only_is_test_code() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [
        FILES[0],
        FILES[1],
        FILES[3],
        ("beta-test", "beta/b_test.rs"),
    ];
    let relations = vec![reference("beta", "alpha", "beta/lib.rs", &[2])];
    let current = snapshot(root, "current", &files, relations, &[]);
    mark(&current, &["alpha/lib.rs", "beta/b_test.rs"], &[]);
    let mut rows = read_rows(&current, "files");
    for row in &mut rows {
        if row["path"] == "beta/b_test.rs" {
            row["test"] = json!("target");
        }
    }
    write_rows(&current, "files", &rows);
    let mut entities = read_rows(&current, "entities");
    for row in &mut entities {
        let fields = row.as_object_mut().expect("entity");
        match fields["name"].as_str() {
            Some("alpha") => {
                fields.remove("test");
                fields.remove("def");
                fields.insert(
                    "decls".to_owned(),
                    json!([{"file":"alpha/lib.rs", "name":[0,0,0,1]},
                           {"file":"beta/b_test.rs", "name":[3,0,3,1]}]),
                );
            }
            Some("beta-test") => {
                fields.insert("test".to_owned(), json!("target"));
            }
            _ => {}
        }
    }
    write_rows(&current, "entities", &entities);
    valid(root, &current);
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    check(root, &current, None, 0);
}

#[test]
fn a_marked_definition_in_a_production_file_is_test_code() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [FILES[0], FILES[1], FILES[3]];
    let relations = vec![
        reference("alpha", "gamma", "alpha/lib.rs", &[1]),
        reference("beta", "alpha", "beta/lib.rs", &[2]),
    ];
    let current = snapshot(root, "current", &files, relations, &[]);
    mark(&current, &[], &[]);
    let mut entities = read_rows(&current, "entities");
    for row in &mut entities {
        if row["name"] == "beta" {
            row["test"] = json!("cfg");
        }
    }
    write_rows(&current, "entities", &entities);
    valid(root, &current);
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    let report = check(root, &current, None, 1);
    let violations = &report["rules"][0]["violations"];
    assert_eq!(violations.as_array().map(Vec::len), Some(1));
    assert_eq!(violations[0]["from"], "alpha");
}

#[test]
fn a_cycle_through_test_code_is_not_a_regression() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [FILES[0], FILES[1]];
    let both = || {
        vec![
            reference("alpha", "beta", "alpha/lib.rs", &[1]),
            reference("beta", "alpha", "beta/lib.rs", &[1]),
        ]
    };
    let before = snapshot(root, "before", &files, vec![], &[]);
    mark(&before, &["beta/lib.rs"], &[]);
    let tested = snapshot(root, "tested", &files, both(), &[]);
    mark(&tested, &["beta/lib.rs"], &[]);
    let used = snapshot(root, "used", &files, both(), &[]);
    mark(&used, &[], &[]);
    let policy = format!("{CYCLES}exclude-tests = true\n");
    fs::write(root.join("gosanja.toml"), policy).expect("policy");
    check(root, &tested, Some(&before), 0);
    check(root, &used, Some(&before), 1);

    // Without the build layer nobody knows which edges the previous snapshot had.
    write_rows(&before, "targets", &[]);
    for table in ["files", "entities"] {
        let mut rows = read_rows(&before, table);
        for row in &mut rows {
            let fields = row.as_object_mut().expect("row");
            fields.remove("targets");
            fields.remove("test");
        }
        write_rows(&before, table, &rows);
    }
    update_manifest(&before, |manifest| {
        manifest["scopes"][0]["layers"]["build"] = json!("not-requested");
        manifest["counts"]["targets"] = json!(0);
    });
    valid(root, &before);
    let report = check(root, &tested, Some(&before), 4);
    let comparison = &report["rules"][0]["comparison"];
    assert_eq!(
        comparison["reason"],
        "snapshot scopes, required layers or tooling cannot be compared"
    );
    let (tested, before) = (path_text(&tested), path_text(&before));
    let output = gosanja(root, &["structure", "check", tested, "--previous", before]);
    let text = String::from_utf8(output.stdout).expect("report");
    let steps = "the rules need the build layer, which the previous snapshot was made without\n    \
                 Index that revision again with --layers base,syntax,build.";
    assert!(text.contains(steps), "{text}");
    assert!(!text.contains("the snapshot was made without"), "{text}");
}

#[test]
fn a_reference_to_an_unresolved_package_is_held_when_it_may_be_a_test() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let policy = WORKSPACE
        .replace("test-site-pattern = '(^|/)tests/'", "exclude-tests = true")
        .replace(
            "allowed = [{ from = \"alpha\", to = \"beta\" }]",
            "allowed = []",
        );
    fs::write(root.join("gosanja.toml"), policy).expect("policy");
    let external = json!({"key":"cargo:beta:pending().",
        "symbol":"fixture cargo beta 1.0.0 pending().",
        "package":{"manager":"cargo","name":"beta","version":"1.0.0"}, "src":"scip:fixture"});
    let gap = skipped("syntax", "test-rows-incomplete", "alpha/lib.rs");
    for (name, gaps, counted) in [("known", &[][..], 1), ("unsure", &[gap], 0)] {
        let current = snapshot(root, name, &[FILES[0], FILES[1]], vec![], &[]);
        write_rows(&current, "externals", std::slice::from_ref(&external));
        let mut relation = reference("alpha", "beta", "alpha/lib.rs", &[3]);
        relation["to"] = external["key"].clone();
        write_rows(&current, "relations", &[relation]);
        mark(&current, &[], gaps);
        update_manifest(&current, |manifest| {
            manifest["counts"]["relations"] = json!(1);
            manifest["counts"]["externals"] = json!(1);
        });
        valid(root, &current);
        let report = check(root, &current, None, if counted == 1 { 0 } else { 4 });
        let unresolved = &report["rules"][0]["workspace"]["unresolved-external"];
        assert_eq!(unresolved.as_array().map(Vec::len), Some(counted), "{name}");
    }
}

#[test]
fn a_test_site_does_not_hide_the_production_sites_of_a_relation() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let mut both = reference("beta", "alpha", "beta/lib.rs", &[2]);
    both["sites"] = json!([
        ["beta/aaa_test.rs", 2, 0, 2, 1],
        ["beta/lib.rs", 2, 0, 2, 1]
    ]);
    let files = [
        FILES[0],
        FILES[1],
        FILES[3],
        ("beta-test", "beta/aaa_test.rs"),
    ];
    let current = snapshot(root, "current", &files, vec![both], &[]);
    mark(&current, &["beta/aaa_test.rs"], &[]);
    valid(root, &current);
    let permitted = DIRECTIONS.replace("exclude-tests = true\n", "").replace(
        "allowed = []",
        r#"allowed = [{ from = "beta", to = "alpha", scope = "test" }]"#,
    );
    for policy in [DIRECTIONS, &permitted] {
        fs::write(root.join("gosanja.toml"), policy).expect("policy");
        let report = check(root, &current, None, 1);
        let rule = &report["rules"][0];
        assert_eq!(rule["reference-site"], "all");
        assert_eq!(
            rule["violations"][0]["sites"],
            json!([{"file":"beta/lib.rs", "line":3}])
        );

        // The rule says that the first site stands for the relation.
        let first = policy.replace("group-by", "reference-site = \"first\"\ngroup-by");
        fs::write(root.join("gosanja.toml"), first).expect("policy");
        let report = check(root, &current, None, 0);
        assert_eq!(report["rules"][0]["reference-site"], "first");
    }
    // A rule that treats tests like other code sees both.
    let everyone = DIRECTIONS.replace("exclude-tests = true\n", "");
    fs::write(root.join("gosanja.toml"), &everyone).expect("policy");
    let report = check(root, &current, None, 1);
    let rule = &report["rules"][0];
    assert_eq!(rule["reference-site"], "all");
    assert_eq!(rule["violations"][0]["scope"], "production");
    assert_eq!(rule["violations"][1]["scope"], "test");

    // Permitting production code as well is a change that a review shows.
    fs::write(root.join("old.toml"), &permitted).expect("policy");
    fs::write(
        root.join("gosanja.toml"),
        permitted.replace(", scope = \"test\"", ""),
    )
    .expect("policy");
    let current = path_text(&current);
    let review = [
        "structure",
        "review",
        current,
        "--previous-config",
        "old.toml",
    ];
    let output = gosanja(root, &review);
    assert_status(&output, 1);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("newly permitted beta -> alpha (production) · 1 reference"),
        "{text}"
    );
}

#[test]
fn only_references_whose_mark_may_be_missing_are_held() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let known = || reference("beta", "alpha", "beta/lib.rs", &[2]);
    let unsure = || reference("gamma", "alpha", "gamma/lib.rs", &[2]);
    let from_test = || reference("beta", "gamma", "beta/lib.rs", &[3]);
    let everyone = DIRECTIONS.replace("exclude-tests = true\n", "");
    for (at, gap) in [
        skipped("syntax", "test-rows-incomplete", "gamma/lib.rs"),
        skipped("syntax", "parse-failed", "gamma/lib.rs"),
        skipped("build", "target-unknown", "gamma/lib.rs"),
        json!({"gap":"position-out-of-range", "layer":"syntax", "file":"gamma/lib.rs",
               "count":1, "src":"adapter:fixture/syntax"}),
    ]
    .into_iter()
    .enumerate()
    {
        let run = |name: &str, relations, marked: &[&str], policy: &str, code| {
            let name = format!("{name}-{at}");
            let dir = root.join(&name);
            if !dir.exists() {
                let files = [FILES[0], FILES[1], FILES[3]];
                snapshot(root, &name, &files, relations, &[]);
                mark(&dir, marked, std::slice::from_ref(&gap));
                valid(root, &dir);
            }
            fs::write(root.join("gosanja.toml"), policy).expect("policy");
            check(root, &dir, None, code)
        };
        // The file of the reference may be test code.
        let report = run("from", vec![unsure()], &[], DIRECTIONS, 4);
        let rule = &report["rules"][0];
        assert_eq!(rule["violations"], json!([]));
        assert_eq!(
            rule["coverage"]["held"]["pairs"],
            json!([{"from":"gamma", "to":"alpha", "scope":"production"}])
        );
        assert!(
            rule["coverage"]["notes"]
                .as_array()
                .expect("notes")
                .iter()
                .any(|note| note["reason"] == "test-classification-unavailable"
                    && note["path"] == "gamma/lib.rs")
        );
        // The file it refers to may be.
        run("to", vec![from_test()], &[], DIRECTIONS, 4);
        // A mark on the other side settles it.
        run("test", vec![from_test()], &["beta/lib.rs"], DIRECTIONS, 0);
        // A reference between files with complete marks is judged.
        let report = run("both", vec![known(), unsure()], &[], DIRECTIONS, 1);
        assert_eq!(report["rules"][0]["violations"][0]["from"], "beta");
        run("both", vec![], &[], &everyone, 1);
        // Tests are not told apart from other code.
        run("from", vec![], &[], &everyone, 1);
    }
}

#[test]
fn a_snapshot_without_the_marks_holds_only_rules_about_tests() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = snapshot(
        root,
        "current",
        &[FILES[0], FILES[1], FILES[3]],
        vec![reference("beta", "alpha", "beta/lib.rs", &[2])],
        &[],
    );
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    let report = check(root, &current, None, 4);
    let coverage = &report["rules"][0]["coverage"];
    assert_eq!(coverage["held"]["count"], 1);
    let notes = coverage["notes"].as_array().expect("notes");
    for layer in ["syntax", "build"] {
        assert!(
            notes.iter().any(
                |note| note["reason"] == "required-layer-unavailable" && note["layer"] == layer
            )
        );
    }
    let args = ["structure", "check", path_text(&current)];
    let hint = "rules need the syntax and build layers";
    let text = |code| {
        let output = gosanja(root, &args);
        assert_status(&output, code);
        String::from_utf8(output.stdout).expect("report")
    };
    assert!(!text(4).contains(hint), "the adapter offers no such layers");
    update_manifest(&current, |m| {
        for layer in ["syntax", "build"] {
            m["scopes"][0]["layers"][layer] = json!("not-requested");
        }
    });
    let report = text(4);
    assert!(report.contains(hint), "{report}");
    assert!(
        report.contains("    Index again with --layers base,syntax,build."),
        "{report}"
    );
    // A rule that reads written attributes needs the syntax layer alone.
    let exclude = "exclude-tests = true";
    let written = DIRECTIONS.replace(
        exclude,
        &format!("{exclude}\ntest-attribute-pattern = 'test'"),
    );
    fs::write(root.join("gosanja.toml"), written).expect("policy");
    let report = text(4);
    assert!(
        report.contains("the rules need the syntax layer, "),
        "{report}"
    );
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    let allowed = r#"allowed = [{ from = "beta", to = "alpha" }]"#;
    fs::write(
        root.join("gosanja.toml"),
        DIRECTIONS.replace("allowed = []", allowed),
    )
    .expect("policy");
    check(root, &current, None, 0);
    fs::write(
        root.join("gosanja.toml"),
        DIRECTIONS.replace("exclude-tests = true\n", ""),
    )
    .expect("policy");
    let report = check(root, &current, None, 1);
    assert_eq!(report["rules"][0]["coverage"]["notes"], json!([]));
}

#[test]
fn a_required_file_that_every_rule_excludes_as_a_test_is_refused() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = expected("go-flow");
    fs::write(
        root.join("gosanja.toml"),
        by_file(
            "exclude-tests = true",
            &[
                ("flow.go", "meter/meter.go", ""),
                ("tagged.go", "flow.go", ""),
                ("zz_generated.go", "flow.go", ""),
            ],
        ),
    )
    .expect("policy");
    for (file, code, message) in [
        ("flow_test.go", 1, "excluded by all rules as a test file"),
        ("flow.go", 0, "indexed and placed"),
    ] {
        let output = gosanja(
            root,
            &[
                "structure",
                "review",
                path_text(&current),
                "--require-file",
                file,
            ],
        );
        assert_status(&output, code);
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(
            text.contains(&format!("required {file} · {message}")),
            "{text}"
        );
    }
}
