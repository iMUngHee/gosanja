use serde_json::json;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use super::support::{
    CYCLES, DIRECTIONS, FILES, assert_status, check, check_report, explain, gosanja, key,
    languages, path_text, read_rows, refer_to_unplaced, reference, snapshot, update_manifest,
    write_rows,
};

#[test]
fn coverage_states() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    let files = &[FILES[0], FILES[1], FILES[3]];
    let permitted = reference("alpha", "beta", "alpha/lib.rs", &[1]);
    let gap = json!({"gap":"source-unavailable","file":"beta/missing.rs","src":"scip:fixture"});
    let note = json!({"gap":"unattributed-references","file":"gamma/lib.rs","count":40,"src":"core:reference-in-body"});
    let complete = snapshot(
        root,
        "complete",
        files,
        vec![permitted.clone()],
        std::slice::from_ref(&note),
    );
    let observed = check_report(root, &complete, None, 0, Some("check-pass.json"));
    assert_eq!(observed["status"], "no-observed-violations");
    let reported_note = &observed["rules"][0]["coverage"]["notes"][0];
    assert_eq!(reported_note["gap"], "unattributed-references");
    assert_eq!(reported_note["groups"], json!(["gamma"]));
    assert_eq!(reported_note["occurrences"], 40);
    let partial = snapshot(
        root,
        "partial",
        files,
        vec![permitted.clone()],
        &[gap.clone(), note.clone()],
    );
    let report = check_report(root, &partial, None, 4, Some("check-held-directions.json"));
    assert_eq!(report["status"], "indeterminate");
    let held = &report["rules"][0]["coverage"]["held"];
    assert_eq!(held["count"], 3);
    assert_eq!(held["incident"], json!(["beta"]));
    assert_eq!(
        held["except"],
        json!([{"from":"alpha","to":"beta","scope":"all"}])
    );
    assert_eq!(
        held["test-permitted"],
        json!([{"from":"beta","to":"alpha","scope":"test"}])
    );
    let affected: Vec<_> = ["alpha", "beta", "gamma"]
        .into_iter()
        .flat_map(|from| {
            ["alpha", "beta", "gamma"]
                .into_iter()
                .map(move |to| (from, to))
        })
        .filter(|(from, to)| {
            from != to
                && (held["incident"] == json!([from]) || held["incident"] == json!([to]))
                && held["except"] != json!([{"from":from,"to":to,"scope":"all"}])
        })
        .map(|(from, to)| {
            (
                from,
                to,
                if held["test-permitted"] == json!([{"from":from,"to":to,"scope":"test"}]) {
                    "production"
                } else {
                    "all"
                },
            )
        })
        .collect();
    assert_eq!(
        affected,
        [
            ("beta", "alpha", "production"),
            ("beta", "gamma", "all"),
            ("gamma", "beta", "all")
        ]
    );
    let violation = snapshot(
        root,
        "violation",
        files,
        vec![permitted, reference("gamma", "alpha", "gamma/lib.rs", &[1])],
        &[gap, note],
    );
    let report = check(root, &violation, None, 1);
    assert_eq!(report["status"], "violation");
    assert_eq!(report["rules"][0]["coverage"]["held"], *held);
    let explain = explain(root, &partial, "gamma");
    let held = &explain["rules"][0]["coverage"]["held"];
    assert_eq!(held["count"], 2);
    assert_eq!(held["touching"], json!(["gamma"]));
    assert!(held.get("except").is_none());
    assert!(held.get("test-permitted").is_none());
    let production = DIRECTIONS.replace("reference-site", "exclude-tests = true\nreference-site");
    fs::write(root.join("gosanja.toml"), production).expect("production policy");
    let report = check(root, &partial, None, 4);
    let held = &report["rules"][0]["coverage"]["held"];
    assert_eq!(held["count"], 3);
    assert_eq!(held["only-production"], true);
    assert!(held.get("test-permitted").is_none());
}

#[test]
fn an_unassigned_file_does_not_hold_declared_directions() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    let current = snapshot(
        root,
        "current",
        FILES,
        vec![
            reference("delta", "alpha", "delta/lib.rs", &[1, 2]),
            reference("alpha", "delta", "alpha/lib.rs", &[1, 2]),
        ],
        &[],
    );
    let report = check(root, &current, None, 0);
    let coverage = &report["rules"][0]["coverage"];
    assert_eq!(coverage["held"]["count"], 0);
    assert!(
        coverage["notes"]
            .as_array()
            .expect("notes")
            .contains(&json!({
                "reason":"unassigned-file", "path":"delta/lib.rs", "groups":[]
            }))
    );
}

#[test]
fn missing_file_holds_are_compact() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let policy = CYCLES
        .replace("no-cycle-regression", "allowed-dependencies")
        .replace(
            "non-increasing = [\"nodes-in-cycles\", \"edges-in-cycles\"]",
            "allowed = []",
        );
    fs::write(root.join("gosanja.toml"), policy).expect("policy");
    let names: Vec<_> = (0..300)
        .map(|i| (format!("m{i}"), format!("src/m{i}.rs")))
        .collect();
    let files: Vec<_> = names
        .iter()
        .map(|(name, file)| (name.as_str(), file.as_str()))
        .collect();
    let gaps: Vec<_> = (0..20)
        .map(|i| {
            json!({
                "gap":"source-unavailable","file":format!("src/missing{i:02}.rs"),"src":"scip:fixture"
            })
        })
        .collect();
    let current = snapshot(root, "current", &files, Vec::new(), &gaps);
    let report = check(root, &current, None, 4);
    let held = &report["rules"][0]["coverage"]["held"];
    assert_eq!(held["count"], 12380);
    assert_eq!(
        held["incident"].as_array().expect("incident files").len(),
        20
    );
    assert!(held.to_string().len() < 1000);
    let explain = explain(root, &current, "src/m0.rs");
    assert_eq!(explain["rules"][0]["coverage"]["held"]["count"], 40);
    assert_eq!(
        explain["rules"][0]["coverage"]["held"]["touching"],
        json!(["src/m0.rs"])
    );
}

#[test]
fn places_rust_basic_virtual_container_from_its_child() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/rust-basic/expected");
    let relay = DIRECTIONS
        .replace("alpha/", "src/lib.rs")
        .replace("beta/", "src/views.rs")
        .replace("[[module]]\nname = \"gamma\"\npaths = [\"gamma/\"]\n", "")
        .replace(
            ", { from = \"beta\", to = \"alpha\", scope = \"test\" }",
            "",
        );
    fs::write(root.join("gosanja.toml"), &relay).expect("module policy");
    let report = check(root, &golden, None, 0);
    assert_eq!(report["rules"][0]["coverage"]["held"]["count"], 0);
    fs::write(
        root.join("gosanja.toml"),
        relay
            .replace("group-by = \"module\"", "group-by = \"file\"")
            .replace(
                "from = \"alpha\", to = \"beta\"",
                "from = \"src/lib.rs\", to = \"src/views.rs\"",
            ),
    )
    .expect("file policy");
    assert_eq!(
        check(root, &golden, None, 0)["rules"][0]["coverage"]["held"]["count"],
        0
    );
}

#[test]
fn filters_sites_and_test_ancestors_with_observed_syntax() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let policy = DIRECTIONS.replace("test-site-pattern",
        "exclude-tests = true\ntest-attribute-pattern = '^#\\[(test|cfg\\(test\\))\\]$'\ntest-entity-and-ancestors = true\ntest-site-pattern");
    fs::write(root.join("gosanja.toml"), &policy).expect("policy");
    let mut child = reference("beta", "alpha", "beta/lib.rs", &[2]);
    child["from"] = json!("cargo:beta:beta().child().");
    let current = snapshot(
        root,
        "current",
        &[FILES[0], FILES[1], FILES[3], ("site", "beta/tests/site.rs")],
        vec![],
        &[],
    );
    let mut entities = read_rows(&current, "entities");
    let mut nested = entities[1].clone();
    nested["key"] = child["from"].clone();
    nested["symbol"] = json!("fixture cargo beta 1.0.0 beta().child().");
    nested["parent"] = json!(key("beta"));
    nested["def"]["name"] = json!([2, 0, 2, 1]);
    nested["def"].as_object_mut().expect("def").remove("body");
    nested["def"]
        .as_object_mut()
        .expect("def")
        .remove("body_src");
    entities.insert(2, nested);
    write_rows(&current, "entities", &entities);
    write_rows(
        &current,
        "relations",
        &[
            child,
            reference("site", "alpha", "beta/tests/site.rs", &[2]),
        ],
    );
    write_rows(
        &current,
        "syntax",
        &[
            json!({"key":key("beta"),"attributes":["#[ cfg( test ) ]"],"src":"adapter:fixture/syntax"}),
        ],
    );
    update_manifest(&current, |m| {
        m["counts"]["entities"] = json!(5);
        m["counts"]["relations"] = json!(2);
        m["counts"]["syntax"] = json!(1);
        m["scopes"][0]["layers"]["syntax"] = json!("present");
    });
    assert_eq!(
        check(root, &current, None, 0)["rules"][0]["coverage"]["observed-pairs"],
        0
    );
    fs::write(
        root.join("gosanja.toml"),
        policy.replace(
            "test-entity-and-ancestors = true",
            "test-entity-and-ancestors = false",
        ),
    )
    .expect("no ancestor filter");
    let report = check(root, &current, None, 1);
    assert_eq!(
        report["rules"][0]["violations"][0]["sites"],
        json!([{"file":"beta/lib.rs","line":3}])
    );
}

/// A Go package has one declaration in each of its files, the test files among them.
#[test]
fn an_entity_declared_in_several_files_is_a_test_only_when_all_of_them_are() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let policy = DIRECTIONS.replace(
        "test-site-pattern",
        "exclude-tests = true\ntest-entity-and-ancestors = true\ntest-site-pattern",
    );
    fs::write(root.join("gosanja.toml"), &policy).expect("policy");
    for (at, (first, observed)) in [("beta/lib.rs", 1), ("beta/tests/a.rs", 0)]
        .into_iter()
        .enumerate()
    {
        let mut child = reference("beta", "alpha", "beta/lib.rs", &[2]);
        child["from"] = json!("cargo:beta:beta().child().");
        let current = snapshot(
            root,
            &format!("current-{at}"),
            &[
                FILES[0],
                FILES[1],
                ("a", "beta/tests/a.rs"),
                FILES[3],
                ("site", "beta/tests/site.rs"),
            ],
            vec![],
            &[],
        );
        let mut entities = read_rows(&current, "entities");
        let package = entities
            .iter()
            .position(|row| row["key"] == json!(key("beta")))
            .expect("package");
        let mut nested = entities[package].clone();
        nested["key"] = child["from"].clone();
        nested["symbol"] = json!("fixture cargo beta 1.0.0 beta().child().");
        nested["parent"] = json!(key("beta"));
        nested["def"]["name"] = json!([2, 0, 2, 1]);
        let row = entities[package].as_object_mut().expect("row");
        row.remove("def");
        row.insert(
            "decls".to_owned(),
            json!([
                {"file": first, "name": [0, 0, 0, 1]},
                {"file": "beta/tests/site.rs", "name": [0, 0, 0, 1]},
            ]),
        );
        entities.insert(package + 1, nested);
        write_rows(&current, "entities", &entities);
        write_rows(&current, "relations", &[child]);
        update_manifest(&current, |m| {
            m["counts"]["entities"] = json!(entities.len());
            m["counts"]["relations"] = json!(1);
        });
        let report = check(root, &current, None, observed);
        assert_eq!(
            report["rules"][0]["coverage"]["observed-pairs"], observed,
            "{first}"
        );
    }
}

#[test]
fn missing_test_rows_hold_nothing_and_every_other_syntax_loss_does() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let in_tests = DIRECTIONS.replace(
        "test-site-pattern",
        "test-attribute-pattern = '^#\\[test\\]$'\ntest-site-pattern",
    );
    let anywhere = in_tests.replace("to = \"alpha\", scope = \"test\"", "to = \"alpha\"");
    let nowhere = in_tests.replace(
        ", { from = \"beta\", to = \"alpha\", scope = \"test\" }",
        "",
    );
    let skipped = |code: &str| {
        json!({"gap":"skipped-file", "layer":"syntax", "file":"beta/lib.rs", "code":code,
               "src":"adapter:fixture/syntax"})
    };
    let position = json!({"gap":"position-out-of-range", "layer":"syntax", "file":"beta/lib.rs",
                          "count":1, "src":"adapter:fixture/syntax"});
    for (at, (gaps, held)) in [
        (vec![], false),
        (vec![skipped("test-rows-incomplete")], false),
        // What an adapter wrote before that code was defined says less.
        (vec![skipped("test-unknown")], true),
        (vec![skipped("parse-failed")], true),
        (
            vec![skipped("parse-failed"), skipped("test-rows-incomplete")],
            true,
        ),
        (vec![position], true),
    ]
    .into_iter()
    .enumerate()
    {
        let current = snapshot(
            root,
            &format!("current-{at}"),
            &[FILES[0], FILES[1], FILES[3]],
            vec![reference("beta", "alpha", "beta/lib.rs", &[2])],
            &[],
        );
        write_rows(&current, "gaps", &gaps);
        update_manifest(&current, |m| {
            m["scopes"][0]["adapter"] =
                json!({"name":"fixture", "version":"1.0.0", "contract":"0.9"});
            m["scopes"][0]["layers"] = json!({"base":"present", "syntax":"present",
                "calls":"not-requested", "build":"not-requested"});
            m["counts"]["gaps"] = json!(gaps.len());
        });
        fs::write(root.join("gosanja.toml"), &anywhere).expect("policy");
        let report = check(root, &current, None, if held { 4 } else { 0 });
        let notes = report["rules"][0]["coverage"]["notes"].to_string();
        for gap in &gaps {
            let code = gap["code"].as_str().unwrap_or("position-out-of-range");
            assert!(notes.contains(code), "{code}: {notes}");
        }
        // The reference has no test attribute. Without all attributes that is not known.
        fs::write(root.join("gosanja.toml"), &in_tests).expect("policy for tests");
        check(root, &current, None, if held { 4 } else { 1 });
        fs::write(root.join("gosanja.toml"), &nowhere).expect("stricter policy");
        check(root, &current, None, 1);
    }
}

#[test]
fn base_failure_and_position_loss_have_different_scope() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    let current = snapshot(
        root,
        "current",
        &[FILES[0], FILES[1], FILES[3]],
        vec![],
        &[
            json!({"gap":"position-out-of-range", "layer":"base", "file":"beta/lib.rs", "count":2, "src":"adapter:fixture/base"}),
        ],
    );
    let report = check(root, &current, None, 4);
    let held = &report["rules"][0]["coverage"]["held"];
    // Of the 4 directions at beta the policy allows the one from alpha.
    assert_eq!(held["count"], 3, "{held}");
    assert_eq!(held["incident"], json!(["beta"]));
    update_manifest(&current, |m| {
        m["scopes"][0]["layers"]["base"] = json!("failed");
    });
    let report = check(root, &current, None, 4);
    assert_eq!(report["rules"][0]["coverage"]["held"]["count"], 5);
    let term = gosanja(root, &["structure", "check", path_text(&current)]);
    assert_status(&term, 4);
    let term = String::from_utf8(term.stdout).expect("text");
    assert!(term.contains("base failed"));
    assert!(term.contains("(position-out-of-range) base"));

    // An occurrence that is lost can be a definition, and then nothing refers to it.
    let current = snapshot(
        root,
        "occurrence",
        &[FILES[0], FILES[1], FILES[3]],
        vec![],
        &[
            json!({"gap":"position-out-of-range", "file":"beta/lib.rs", "count":2, "src":"scip:fixture"}),
        ],
    );
    let report = check(root, &current, None, 4);
    let held = &report["rules"][0]["coverage"]["held"];
    assert_eq!(held["count"], 3, "{held}");
    assert_eq!(held["incident"], json!(["beta"]));
}

#[test]
fn a_target_without_a_place_holds_the_directions_from_its_users() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    let files = [FILES[0], FILES[1], FILES[3]];
    let current = snapshot(root, "current", &files, vec![], &[]);
    refer_to_unplaced(&current, &[("gamma", "gamma/lib.rs")]);
    let report = check(root, &current, None, 4);
    let held = &report["rules"][0]["coverage"]["held"];
    assert_eq!(held["count"], 2, "{held}");
    assert_eq!(held["outgoing"], json!(["gamma"]));
    assert!(held.get("incident").is_none(), "{held}");
}

#[test]
fn an_explanation_names_what_holds_a_direction_at_its_other_end() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let lost = json!({"gap":"source-unavailable","file":"gamma/lost.rs","src":"scip:fixture"});
    let files = [FILES[0], FILES[1], FILES[3]];
    let current = snapshot(root, "current", &files, vec![], &[lost]);
    let cause = json!([{"reason":"missing-observation","path":"gamma/lost.rs",
                        "gap":"source-unavailable","groups":["gamma"]}]);
    let every = DIRECTIONS.replace(
        "allowed = [",
        "allowed = [{ from = \"alpha\", to = \"gamma\" }, { from = \"gamma\", to = \"alpha\" }, ",
    );
    let cycles = DIRECTIONS
        .replace("allowed-dependencies", "no-cycles")
        .replace("allowed = [", "# allowed = [");
    for (policy, held, notes) in [
        (DIRECTIONS, 2, &cause),
        // Alpha and gamma can use each other, so what gamma lacks decides nothing about alpha.
        (every.as_str(), 0, &json!([])),
        (cycles.as_str(), 4, &cause),
    ] {
        fs::write(root.join("gosanja.toml"), policy).expect("policy");
        let report = explain(root, &current, "alpha");
        let coverage = &report["rules"][0]["coverage"];
        assert_eq!(coverage["held"]["count"], held, "{coverage}");
        assert_eq!(coverage["notes"], *notes);
    }
}

#[test]
fn an_explanation_leaves_out_what_only_permitted_directions_lack() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let lost = |file: &str| json!({"gap":"source-unavailable","file":file,"src":"scip:fixture"});
    let files = [FILES[0], FILES[1], FILES[3]];
    let both = snapshot(
        root,
        "both",
        &files,
        vec![],
        &[lost("beta/lost.rs"), lost("gamma/lost.rs")],
    );
    let open = snapshot(root, "open", &files, vec![], &[lost("gamma/lost.rs")]);
    refer_to_unplaced(&open, &[("beta", "beta/lib.rs")]);
    // Beta lacks a file and the place of something that it uses.
    let twice = snapshot(root, "twice", &files, vec![], &[lost("beta/lost.rs")]);
    refer_to_unplaced(&twice, &[("beta", "beta/lib.rs")]);
    let itself = snapshot(root, "itself", &files, vec![], &[lost("alpha/lost.rs")]);
    refer_to_unplaced(&itself, &[("beta", "beta/lib.rs")]);
    let direction = |from: &str, to: &str| format!("{{ from = \"{from}\", to = \"{to}\" }}");
    let beta = [direction("alpha", "beta"), direction("beta", "alpha")].join(", ");
    for (map, allowed, count, causes) in [
        // What beta lacks is about directions that the policy allows.
        (&both, beta.clone(), 2, vec!["gamma/lost.rs"]),
        (
            &both,
            direction("alpha", "beta"),
            3,
            vec!["beta/lost.rs", "gamma/lost.rs"],
        ),
        // Alpha to beta is held for the file alone. What else beta lacks is there all the same.
        (
            &twice,
            direction("beta", "alpha"),
            1,
            vec!["beta/lib.rs", "beta/lost.rs"],
        ),
        (&twice, beta.clone(), 0, vec![]),
        // Alpha to beta is held for what alpha lacks, and beta is its other end.
        (
            &itself,
            direction("beta", "alpha"),
            3,
            vec!["alpha/lost.rs", "beta/lib.rs"],
        ),
        (&itself, beta.clone(), 2, vec!["alpha/lost.rs"]),
        // The place that is missing for beta says nothing about directions to beta.
        (&open, direction("beta", "alpha"), 2, vec!["gamma/lost.rs"]),
        (
            &open,
            direction("alpha", "beta"),
            3,
            vec!["beta/lib.rs", "gamma/lost.rs"],
        ),
    ] {
        let start = DIRECTIONS.find("allowed = [").expect("permissions");
        let policy = format!("{}allowed = [{allowed}]\n", &DIRECTIONS[..start]);
        fs::write(root.join("gosanja.toml"), policy).expect("policy");
        let report = explain(root, map, "alpha");
        let coverage = &report["rules"][0]["coverage"];
        assert_eq!(coverage["held"]["count"], count, "{allowed}: {coverage}");
        let notes = coverage["notes"].as_array().expect("notes").iter();
        let mut named: Vec<_> = notes
            .map(|note| note["path"].as_str().expect("path"))
            .collect();
        named.sort_unstable();
        assert_eq!(named, causes, "{allowed}: {coverage}");
    }
}

#[test]
fn an_explanation_names_a_doubt_that_only_the_other_end_has() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let start = DIRECTIONS.find("allowed = [").expect("permissions");
    let policy = format!(
        "{}allowed = [{{ from = \"beta\", to = \"alpha\" }}]\n",
        &DIRECTIONS[..start]
    );
    fs::write(root.join("gosanja.toml"), policy).expect("policy");
    let files = [FILES[0], FILES[1], FILES[3]];
    // Gamma uses something that alpha or gamma defines, beta something that beta or gamma does.
    let uses = vec![
        reference("gamma", "x", "gamma/lib.rs", &[2]),
        reference("beta", "y", "beta/lib.rs", &[2]),
    ];
    let shared = |name: &str, modules: [&str; 2]| {
        let sites = modules.map(|module| {
            json!({"file":format!("{module}/lib.rs"), "name":[8,0,8,1], "src":"scip:fixture"})
        });
        json!({"key":key(name), "symbol":format!("fixture cargo {name} 1.0.0 {name}()."),
               "kind":"rust:function", "role":"callable", "name":name, "decls":sites,
               "src":"scip:fixture"})
    };
    let current = snapshot(root, "current", &files, vec![], &[]);
    let mut entities = read_rows(&current, "entities");
    entities.push(shared("x", ["alpha", "gamma"]));
    entities.push(shared("y", ["beta", "gamma"]));
    write_rows(&current, "entities", &entities);
    let mut uses = uses;
    uses.sort_by_key(|row| row["from"].to_string());
    write_rows(&current, "relations", &uses);
    update_manifest(&current, |m| {
        m["counts"]["entities"] = json!(5);
        m["counts"]["relations"] = json!(2);
    });
    assert_status(&gosanja(root, &["validate", path_text(&current)]), 0);
    let coverage = explain(root, &current, "alpha")["rules"][0]["coverage"].take();
    assert_eq!(
        coverage["held"]["pairs"],
        json!([{"from":"gamma","to":"alpha","scope":"all"}])
    );
    let paths = |coverage: &serde_json::Value| -> Vec<String> {
        let notes = coverage["notes"].as_array().expect("notes").iter();
        notes
            .map(|note| note["path"].as_str().unwrap_or("none").to_owned())
            .collect()
    };
    assert_eq!(
        paths(&coverage),
        ["beta/lib.rs", "gamma/lib.rs"],
        "{coverage}"
    );
}

#[test]
fn an_explanation_names_a_loss_that_no_module_can_be_told_for() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let map = languages(root, "map");
    let mut gaps = read_rows(&map, "gaps");
    // No module has a file of this scope.
    gaps.insert(
        0,
        json!({"gap":"document-outside-root", "layer":"base", "scope":"go@nested", "count":1,
               "src":"scip:scip-go"}),
    );
    write_rows(&map, "gaps", &gaps);
    update_manifest(&map, |m| m["counts"]["gaps"] = json!(gaps.len()));
    let policy = DIRECTIONS
        .replace("\"alpha/\"", "\"src/lib.rs\"")
        .replace("\"beta/\"", "\"src/views.rs\"");
    fs::write(root.join("gosanja.toml"), policy).expect("policy");
    let coverage = explain(root, &map, "alpha")["rules"][0]["coverage"].take();
    assert_eq!(coverage["held"]["scope"], true, "{coverage}");
    let notes = coverage["notes"].as_array().expect("notes").iter();
    let causes: Vec<_> = notes
        .filter(|note| note["gap"] == "document-outside-root")
        .collect();
    assert_eq!(causes.len(), 1, "{coverage}");
}

fn collision_snapshot(root: &Path) -> PathBuf {
    let current = snapshot(
        root,
        "current",
        &[FILES[0], FILES[1], FILES[3]],
        vec![],
        &[],
    );
    let mut entities = read_rows(&current, "entities");
    entities[1]["kind"] = json!("rust:module");
    let mut left = entities[0].clone();
    let group_key = key("alpha");
    left["key"] = json!(format!("{group_key}~1"));
    left["member_of"] = json!(group_key);
    let mut right = left.clone();
    right["key"] = json!(format!("{group_key}~2"));
    right["def"]["file"] = json!("beta/lib.rs");
    right["def"]["name"] = json!([1, 0, 1, 1]);
    right["def"].as_object_mut().expect("def").remove("body");
    right["def"]
        .as_object_mut()
        .expect("def")
        .remove("body_src");
    entities[0].as_object_mut().expect("entity").remove("def");
    entities[0].as_object_mut().expect("entity").remove("kind");
    entities[0]["group"] = json!(true);
    entities[0]["src"] = json!("core:identity");
    entities.splice(1..1, [left, right]);
    write_rows(&current, "entities", &entities);
    write_rows(
        &current,
        "relations",
        &[
            reference("gamma", "alpha", "gamma/lib.rs", &[2, 3]),
            reference("gamma", "beta", "gamma/lib.rs", &[4]),
        ],
    );
    write_rows(
        &current,
        "gaps",
        &[json!({"gap":"symbol-collision",
        "keys":[group_key,format!("{group_key}~1"),format!("{group_key}~2")],"src":"core:identity"})],
    );
    update_manifest(&current, |m| {
        m["counts"]["entities"] = json!(5);
        m["counts"]["relations"] = json!(2);
        m["counts"]["gaps"] = json!(1);
    });
    current
}

#[test]
fn collision_candidates_hold_only_their_directions_and_aggregate_sites() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = collision_snapshot(root);
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    let report = check(root, &current, None, 1);
    let coverage = &report["rules"][0]["coverage"];
    assert_eq!(coverage["held"]["count"], 2);
    assert_eq!(
        coverage["held"]["pairs"],
        json!([
        {"from":"gamma","to":"alpha","scope":"all"},
        {"from":"gamma","to":"beta","scope":"all"}])
    );
    assert_eq!(
        coverage["notes"],
        json!([{
            "reason":"reference-placement-unavailable","path":"gamma/lib.rs",
            "groups":["alpha","beta","gamma"],"occurrences":2
        }])
    );
    let focused = explain(root, &current, "alpha");
    let held = &focused["rules"][0]["coverage"]["held"];
    assert_eq!(held["count"], 1);
    assert_eq!(
        held["pairs"],
        json!([{"from":"gamma","to":"alpha","scope":"all"}])
    );
    let production = DIRECTIONS.replace("reference-site", "exclude-tests = true\nreference-site");
    fs::write(root.join("gosanja.toml"), production).expect("production policy");
    let focused = explain(root, &current, "alpha");
    assert_eq!(
        focused["rules"][0]["coverage"]["held"]["pairs"],
        json!([{"from":"gamma","to":"alpha","scope":"production"}])
    );
}

#[test]
fn compact_selection_combines_directory_gaps_and_candidate_directions() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = collision_snapshot(root);
    let allowed = DIRECTIONS.replace(
        "allowed = [",
        "allowed = [{ from = \"gamma\", to = \"alpha\" }, { from = \"alpha\", to = \"gamma\" }, ",
    );
    fs::write(root.join("gosanja.toml"), allowed).expect("policy");
    let mut gaps = read_rows(&current, "gaps");
    gaps.insert(
        0,
        json!({"gap":"source-unavailable","file":"beta/missing.rs","src":"scip:fixture"}),
    );
    write_rows(&current, "gaps", &gaps);
    update_manifest(&current, |m| {
        m["counts"]["gaps"] = json!(2);
    });
    let report = check(root, &current, None, 1);
    let held = &report["rules"][0]["coverage"]["held"];
    assert_eq!(held["count"], 3);
    assert!(held.get("pairs").is_none());
    assert_eq!(
        held["except"],
        json!([{"from":"alpha","to":"beta","scope":"all"}])
    );
}

#[test]
fn direct_placement_and_excluded_kinds_filter_targets() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = collision_snapshot(root);
    let direct = DIRECTIONS.replace(
        "reference-site = \"all\"",
        "reference-site = \"all\"\ntarget-placement = \"direct-definition\"",
    );
    fs::write(root.join("gosanja.toml"), &direct).expect("direct definitions");
    let report = check(root, &current, None, 1);
    assert_eq!(report["rules"][0]["coverage"]["held"]["count"], 0);
    assert_eq!(
        report["rules"][0]["coverage"]["notes"][0]["reason"],
        "no-direct-definition"
    );
    assert_eq!(report["rules"][0]["coverage"]["notes"][0]["occurrences"], 1);
    let text = gosanja(root, &["structure", "check", path_text(&current)]);
    assert!(String::from_utf8_lossy(&text.stdout).contains(" · 1 occurrence\n"));
    fs::write(
        root.join("gosanja.toml"),
        direct + "\nexclude-target-kinds = [\"rust:module\"]\n",
    )
    .expect("excluded kind");
    let report = check(root, &current, None, 0);
    assert_eq!(report["rules"][0]["coverage"]["observed-pairs"], 0);
}

#[test]
fn incomplete_group_declarations_name_the_affected_files_and_groups() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let declaration = DIRECTIONS.replace("paths = [\"beta/\"]", "paths = [\"beta/\", \"alpha/\"]")
        + "\n[[module]]\nname = \"empty\"\npaths = [\"empty/\"]\n";
    fs::write(root.join("gosanja.toml"), declaration).expect("policy");
    let files = [FILES[0], FILES[1], FILES[3], ("spare", "spare/lib.rs")];
    let current = snapshot(root, "current", &files, Vec::new(), &[]);
    let report = check(root, &current, None, 4);
    let notes = report["rules"][0]["coverage"]["notes"]
        .as_array()
        .expect("coverage notes");
    assert!(notes.iter().any(|note| note
        == &json!({
            "reason":"overlapping-groups", "path":"alpha/lib.rs", "groups":["alpha","beta"]
        })));
    assert!(notes.iter().any(|note| note
        == &json!({
            "reason":"unassigned-file", "path":"spare/lib.rs", "groups":[]
        })));
    assert!(notes.iter().any(|note| note
        == &json!({
            "reason":"empty-group", "groups":["empty"]
        })));
}
