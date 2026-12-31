//! `structure diagram` writes the modules of a rule and what they refer to for a renderer.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use super::support::{
    CYCLES, WORKSPACE, assert_status, gosanja, mark, path_text, refer_to_unplaced, reference,
    snapshot, update_manifest, write_rows,
};

const MODULES: &[&str] = &["alpha", "beta", "class", "delta-x", "gamma"];

/// A rule that allows every direction.
const CIRCLES: &str = r#"
[[rule]]
name = "circles"
kind = "no-cycle-regression"
group-by = "module"
non-increasing = ["nodes-in-cycles"]
reference-site = "all"
test-site-pattern = '(^|/)tests/'
"#;

/// One module for each of `modules`, a directory of its name, and a rule that allows `allowed`.
fn policy(modules: &[&str], allowed: &[(&str, &str)]) -> String {
    use std::fmt::Write as _;
    let mut text = "format-version = 1\n[scope]\ninclude = [\".\"]\n".to_owned();
    for name in modules {
        writeln!(text, "[[module]]\nname = \"{name}\"\npaths = [\"{name}/\"]").expect("text");
    }
    text.push_str("[[rule]]\nname = \"directions\"\nkind = \"allowed-dependencies\"\n");
    text.push_str("group-by = \"module\"\nreference-site = \"all\"\ntest-site-pattern = '(^|/)tests/'\nallowed = [\n");
    for (from, to) in allowed {
        writeln!(text, "  {{ from = \"{from}\", to = \"{to}\" }},").expect("text");
    }
    text.push_str("]\n");
    text
}

/// A snapshot in which each pair of modules has as many references as the number says.
fn world(root: &Path, name: &str, modules: &[&str], uses: &[(&str, &str, u32)]) {
    let paths: Vec<_> = modules
        .iter()
        .map(|name| format!("{name}/lib.rs"))
        .collect();
    let names = modules.iter().copied();
    let files: Vec<_> = names.zip(paths.iter().map(String::as_str)).collect();
    let relations: Vec<Value> = uses
        .iter()
        .map(|&(from, to, count)| {
            let lines: Vec<_> = (0..count).collect();
            reference(from, to, &format!("{from}/lib.rs"), &lines)
        })
        .collect();
    snapshot(root, name, &files, relations, &[]);
}

fn diagram(root: &Path, args: &[&str]) -> (String, String) {
    let output = gosanja(root, &[&["structure", "diagram"], args].concat());
    assert_status(&output, 0);
    let text = |bytes| String::from_utf8(bytes).expect("UTF-8");
    (text(output.stdout), text(output.stderr))
}

fn refused(root: &Path, args: &[&str]) -> String {
    let output = gosanja(root, &[&["structure", "diagram"], args].concat());
    assert_status(&output, 2);
    assert_eq!(output.stdout, b"");
    String::from_utf8(output.stderr).expect("UTF-8")
}

#[test]
fn what_the_drawn_arrows_lead_along_is_only_written_down() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let allowed = [
        ("alpha", "beta"),
        ("alpha", "class"),
        ("alpha", "delta-x"),
        ("beta", "class"),
        ("class", "delta-x"),
    ];
    fs::write(root.join("gosanja.toml"), policy(MODULES, &allowed)).expect("policy");
    let uses = [
        ("alpha", "beta", 1),
        ("alpha", "class", 9),
        ("alpha", "delta-x", 9),
        ("beta", "class", 1),
        ("class", "delta-x", 1),
    ];
    world(root, "before", MODULES, &uses);
    let (text, told) = diagram(root, &["before"]);
    assert_eq!(told, "");
    assert_eq!(
        text,
        "\
---
title: \"directions: 3 of 5 directions drawn, solid arrows lead along the rest\"
---
%% Written by `gosanja structure diagram`.
flowchart TD
  alpha
  beta
  m_class[\"class\"]
  delta_x[\"delta-x\"]
  gamma
  alpha --> beta
  beta --> m_class
  m_class --> delta_x
  %% Not drawn, because solid arrows lead there:
  %% alpha --> m_class
  %% alpha --> delta_x
"
    );
    // Without a circle the text is the same as long as the directions are.
    let more = uses.map(|(from, to, count)| (from, to, count + 1));
    world(root, "more", MODULES, &more);
    assert_eq!(diagram(root, &["more"]).0, text);
    world(root, "less", MODULES, &uses[1..]);
    assert_ne!(diagram(root, &["less"]).0, text);
}

#[test]
fn a_direction_that_is_not_allowed_is_always_drawn() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let allowed = [("alpha", "beta"), ("beta", "gamma")];
    fs::write(root.join("gosanja.toml"), policy(MODULES, &allowed)).expect("policy");
    let uses = [
        ("alpha", "beta", 1),
        ("alpha", "gamma", 1),
        ("beta", "gamma", 1),
        ("gamma", "alpha", 9),
    ];
    world(root, "after", MODULES, &uses);
    let (text, told) = diagram(root, &["after"]);
    assert_eq!(told, "");
    // The allowed arrows lead from alpha to gamma, and gamma to alpha closes a circle.
    let arrows = "\
  alpha --> beta
  beta --> gamma
  alpha ==>|not allowed| gamma
  gamma ==>|not allowed| alpha
  linkStyle 2,3 stroke:#d1242f,color:#d1242f
";
    assert!(text.ends_with(arrows), "{text}");
    assert!(text.contains("title: \"directions\"\n"), "{text}");
}

#[test]
fn the_circle_is_opened_where_the_fewest_references_are() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let uses = [
        ("alpha", "beta", 5),
        ("beta", "gamma", 5),
        ("gamma", "alpha", 2),
        ("alpha", "gamma", 5),
        ("gamma", "beta", 1),
    ];
    let allowed = uses.map(|(from, to, _)| (from, to));
    fs::write(root.join("gosanja.toml"), policy(MODULES, &allowed)).expect("policy");
    world(root, "after", MODULES, &uses);
    let (text, told) = diagram(root, &["after"]);
    let arrows = "\
  alpha --> beta
  beta --> gamma
  gamma -.-> alpha
  gamma -.-> beta
  %% Not drawn, because solid arrows lead there:
  %% alpha --> gamma
";
    assert!(text.ends_with(arrows), "{text}");
    assert!(text.contains("drawn, solid arrows lead along the rest; dotted arrows close circles"));
    assert!(told.contains("fewer references, 3 of 18:\n  gamma -> alpha: 2\n  gamma -> beta: 1\n"));
}

#[test]
fn a_circle_of_too_many_modules_is_drawn_whole() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let names: Vec<_> = (10..30).map(|number| format!("m{number}")).collect();
    let modules: Vec<_> = names.iter().map(String::as_str).collect();
    for (size, dotted) in [(18, 1), (19, 0)] {
        let circle = &modules[..size];
        let next = circle.iter().cycle().skip(1);
        let uses: Vec<_> = circle.iter().zip(next).map(|(&a, &b)| (a, b, 1)).collect();
        let allowed: Vec<_> = uses.iter().map(|&(from, to, _)| (from, to)).collect();
        fs::write(root.join("gosanja.toml"), policy(&modules, &allowed)).expect("policy");
        let name = format!("of-{size}");
        world(root, &name, &modules, &uses);
        let (text, told) = diagram(root, &[&name]);
        assert_eq!(text.matches(" -.-> ").count(), dotted, "{text}");
        assert_eq!(text.matches(" --> ").count(), size - dotted, "{text}");
        let whole = "%% A circle of 19 modules is too large to be put in order.\n";
        assert_eq!(text.contains(whole), dotted == 0, "{text}");
        assert_eq!(
            told.contains("a circle of 19 modules"),
            dotted == 0,
            "{told}"
        );
    }
    // A small one beside it is put in order all the same.
    let small = [("alpha", "beta", 2), ("beta", "alpha", 1)];
    let circle = &modules[..19];
    let next = circle.iter().cycle().skip(1);
    let mut uses: Vec<_> = circle.iter().zip(next).map(|(&a, &b)| (a, b, 1)).collect();
    uses.extend(small);
    let modules = [&["alpha", "beta"], circle].concat();
    let allowed: Vec<_> = uses.iter().map(|&(from, to, _)| (from, to)).collect();
    fs::write(root.join("gosanja.toml"), policy(&modules, &allowed)).expect("policy");
    world(root, "both", &modules, &uses);
    let (text, told) = diagram(root, &["both"]);
    assert_eq!(text.matches(" -.-> ").count(), 1, "{text}");
    assert!(text.contains("  beta -.-> alpha\n"), "{text}");
    assert!(told.contains("a circle of 19 modules"), "{told}");
    assert!(
        told.contains("fewer references, 1 of 22:\n  beta -> alpha: 1\n"),
        "{told}"
    );
}

#[test]
fn the_diagram_is_of_a_rule_between_modules() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    world(
        root,
        "after",
        MODULES,
        &[("alpha", "beta", 1), ("beta", "alpha", 2)],
    );
    fs::write(root.join("gosanja.toml"), CYCLES).expect("policy");
    assert!(refused(root, &["after"]).contains("groups by module"));
    assert!(refused(root, &[]).contains("expected structure diagram SNAPSHOT"));
    let both = policy(MODULES, &[("beta", "alpha")]) + CIRCLES;
    fs::write(root.join("both.toml"), both).expect("policy");
    let (first, _) = diagram(root, &["after", "--config", "both.toml"]);
    assert!(first.contains("title: \"directions\"\n"), "{first}");
    assert!(first.contains("alpha ==>|not allowed| beta\n"), "{first}");
    let named = ["after", "--config", "both.toml", "--rule", "circles"];
    let (second, _) = diagram(root, &named);
    assert!(
        second.contains("  beta --> alpha\n  alpha -.-> beta\n"),
        "{second}"
    );
    let title = "title: \"circles: dotted arrows close circles\"\n";
    assert!(second.contains(title), "{second}");
    let unknown = refused(root, &["after", "--config", "both.toml", "--rule", "other"]);
    assert!(unknown.contains("no rule other"), "{unknown}");
}

#[test]
fn a_snapshot_that_cannot_tell_tests_makes_no_diagram() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    world(root, "after", MODULES, &[("alpha", "beta", 1)]);
    let marks = policy(MODULES, &[("alpha", "beta")])
        .replace("test-site-pattern = '(^|/)tests/'", "exclude-tests = true");
    fs::write(root.join("gosanja.toml"), marks).expect("policy");
    assert!(refused(root, &["after"]).contains("lacks a layer"));
    let dir = root.join("after");
    update_manifest(&dir, |manifest| {
        for layer in ["syntax", "build"] {
            manifest["scopes"][0]["layers"][layer] = "present".into();
        }
    });
    assert_status(&gosanja(root, &["validate", path_text(&dir)]), 0);
    let (text, _) = diagram(root, &["after"]);
    assert!(text.ends_with("  alpha --> beta\n"), "{text}");
}

#[test]
fn a_direction_that_a_check_holds_is_drawn_as_not_settled() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let uses = [
        ("alpha", "beta", 1),
        ("beta", "alpha", 1),
        ("gamma", "alpha", 1),
    ];
    world(root, "after", MODULES, &uses);
    // Nothing says whether the file of gamma is a test.
    let unknown = json!({"gap":"skipped-file", "file":"gamma/lib.rs", "layer":"build",
                         "code":"target-unknown", "src":"adapter:fixture/build"});
    mark(&root.join("after"), &[], &[unknown]);
    assert_status(&gosanja(root, &["validate", "after"]), 0);
    let marks = policy(MODULES, &[("alpha", "beta")])
        .replace("test-site-pattern = '(^|/)tests/'", "exclude-tests = true");
    fs::write(root.join("gosanja.toml"), marks).expect("policy");
    let (text, told) = diagram(root, &["after"]);
    let arrows = "\
  alpha --> beta
  gamma -.->|not settled| alpha
  beta ==>|not allowed| alpha
  linkStyle 2 stroke:#d1242f,color:#d1242f
";
    assert!(text.ends_with(arrows), "{text}");
    let title = "title: \"directions: not every direction is settled\"\n";
    assert!(text.contains(title), "{text}");
    assert!(told.contains("cannot settle every direction"), "{told}");
}

#[test]
fn a_reference_to_a_package_that_no_definition_answers_breaks_no_rule() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let deny = WORKSPACE.replace(
        "allowed = [{ from = \"alpha\", to = \"beta\" }]",
        "allowed = []",
    );
    fs::write(root.join("gosanja.toml"), deny).expect("policy");
    let mut pending = reference("alpha", "beta", "alpha/lib.rs", &[3]);
    pending["to"] = json!("cargo:beta:pending().");
    let external = json!({"key":"cargo:beta:pending().",
                          "symbol":"fixture cargo beta 1.0.0 pending().",
                          "package":{"manager":"cargo", "name":"beta", "version":"1.0.0"},
                          "src":"scip:fixture"});
    let found = reference("alpha", "beta", "alpha/lib.rs", &[1]);
    for (name, relations, status, arrow) in [
        ("missing", vec![pending.clone()], 0, "-.->|not settled|"),
        ("both", vec![found, pending], 1, "==>|not allowed|"),
    ] {
        world(root, name, &["alpha", "beta"], &[]);
        let dir = root.join(name);
        write_rows(&dir, "externals", std::slice::from_ref(&external));
        write_rows(&dir, "relations", &relations);
        update_manifest(&dir, |manifest| {
            manifest["counts"]["externals"] = 1.into();
            manifest["counts"]["relations"] = relations.len().into();
        });
        assert_status(&gosanja(root, &["structure", "check", name]), status);
        let (text, _) = diagram(root, &[name]);
        assert!(text.contains(&format!("  alpha {arrow} beta\n")), "{text}");
        assert!(!text.contains(" --> "), "{text}");
    }
    fs::write(root.join("gosanja.toml"), WORKSPACE).expect("policy");
    let (text, _) = diagram(root, &["missing"]);
    assert!(text.ends_with("  alpha --> beta\n"), "{text}");
}

#[test]
fn a_test_is_in_the_picture_only_when_it_breaks_the_rule() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [
        ("alpha", "alpha/lib.rs"),
        ("beta", "beta/lib.rs"),
        ("gamma", "gamma/lib.rs"),
        ("probe", "beta/tests/probe.rs"),
    ];
    let relations = vec![
        reference("beta", "alpha", "beta/lib.rs", &[1]),
        reference("gamma", "beta", "gamma/lib.rs", &[1]),
        reference("probe", "alpha", "beta/tests/probe.rs", &[1]),
        reference("probe", "gamma", "beta/tests/probe.rs", &[2]),
    ];
    snapshot(root, "after", &files, relations, &[]);
    let modules = ["alpha", "beta", "gamma"];
    let allowed = [("beta", "alpha"), ("gamma", "beta")];
    let strict = policy(&modules, &allowed);
    let modules = "flowchart TD\n  gamma\n  beta\n  alpha\n";
    let arrows = "  gamma --> beta\n  beta --> alpha\n";
    let forbidden = "  beta ==>|not allowed in tests| gamma\n  \
                     linkStyle 2 stroke:#d1242f,color:#d1242f\n";
    let only = "  %% Not drawn, because only tests have it:\n  %% beta --> gamma\n";
    let permitted = strict.replace(
        "allowed = [\n",
        "allowed = [\n  { from = \"beta\", to = \"gamma\", scope = \"test\" },\n",
    );
    let without = strict.replace("allowed = [\n", "exclude-tests = true\nallowed = [\n");
    for (policy, status, more, tests) in [
        (&strict, 1, forbidden, ""),
        (&permitted, 0, only, ""),
        (&without, 0, "", " Tests are left out."),
    ] {
        fs::write(root.join("gosanja.toml"), policy).expect("policy");
        assert_status(&gosanja(root, &["structure", "check", "after"]), status);
        let (text, told) = diagram(root, &["after"]);
        let whole = format!(
            "---\ntitle: \"directions\"\n---\n\
             %% Written by `gosanja structure diagram`.{tests}\n{modules}{arrows}{more}"
        );
        assert_eq!((text, told), (whole, String::new()));
    }
}

#[test]
fn a_module_with_missing_evidence_is_dashed_when_a_check_holds_its_directions() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let modules = ["alpha", "beta", "gamma"];
    let lost = |name: &str| json!({"gap":"source-unavailable", "file":format!("{name}/lost.rs"), "src":"scip:fixture"});
    let moved = json!({"gap":"position-out-of-range", "file":"gamma/lib.rs",
                       "count":1, "src":"scip:fixture"});
    let outside = json!({"gap":"document-outside-root", "layer":"base", "count":1,
                         "src":"scip:fixture"});
    let files = modules.map(|name| format!("{name}/lib.rs"));
    let files = [0, 1, 2].map(|at| (modules[at], files[at].as_str()));
    let mut every = Vec::new();
    for from in modules {
        every.extend(
            modules
                .map(|to| (from, to))
                .iter()
                .filter(|(_, to)| from != *to),
        );
    }
    let of_gamma: Vec<_> = every
        .iter()
        .copied()
        .filter(|&(from, to)| [from, to].contains(&"gamma") || (from, to) == ("alpha", "beta"))
        .collect();
    let from_gamma = [("alpha", "beta"), ("gamma", "alpha"), ("gamma", "beta")];
    let one = &every[..1];
    for (at, (gaps, allowed, open)) in [
        (vec![lost("gamma")], every.as_slice(), None),
        (vec![lost("gamma")], one, Some("gamma")),
        // Every direction of gamma is allowed, so what is missing there decides nothing.
        (vec![lost("alpha"), lost("gamma")], &of_gamma, Some("alpha")),
        // A lost position can be one of a definition and hide what refers to it.
        (vec![moved.clone()], every.as_slice(), None),
        (vec![moved], &from_gamma, Some("gamma")),
        // Nothing says which module this one belongs to.
        (vec![outside.clone()], &every, None),
        (vec![outside.clone()], one, Some("alpha,beta,gamma")),
    ]
    .into_iter()
    .enumerate()
    {
        let used = reference("alpha", "beta", "alpha/lib.rs", &[1]);
        let name = format!("after-{at}");
        snapshot(root, &name, &files, vec![used], &gaps);
        fs::write(root.join("gosanja.toml"), policy(&modules, allowed)).expect("policy");
        let status = if open.is_some() { 4 } else { 0 };
        assert_status(&gosanja(root, &["structure", "check", &name]), status);
        assert_open(&diagram(root, &[&name]), "directions", open);
    }
    // Gamma can use anything, and what uses gamma is known.
    let used = reference("alpha", "beta", "alpha/lib.rs", &[1]);
    let map = snapshot(root, "unplaced", &files, vec![used], &[]);
    refer_to_unplaced(&map, &[("gamma", "gamma/lib.rs")]);
    for (allowed, open) in [(from_gamma.as_slice(), None), (one, Some("gamma"))] {
        fs::write(root.join("gosanja.toml"), policy(&modules, allowed)).expect("policy");
        assert_open(&diagram(root, &["unplaced"]), "directions", open);
    }
    fs::write(root.join("gosanja.toml"), policy(&modules, &[]) + CIRCLES).expect("policy");
    for (name, gaps, open) in [
        ("whole", vec![], None),
        ("without-gamma", vec![lost("gamma")], Some("gamma")),
        ("without-any", vec![outside], Some("alpha,beta,gamma")),
    ] {
        let used = reference("alpha", "beta", "alpha/lib.rs", &[1]);
        snapshot(root, name, &files, vec![used], &gaps);
        let drawn = diagram(root, &[name, "--rule", "circles"]);
        assert_open(&drawn, "circles", open);
    }
}

/// Checks a picture in which alpha refers to beta and the modules `open` are dashed.
fn assert_open((text, told): &(String, String), rule: &str, open: Option<&str>) {
    let (title, dashes) = open.map_or_else(Default::default, |open| {
        (
            ": not every direction is settled",
            format!("  classDef open stroke-dasharray:4\n  class {open} open\n"),
        )
    });
    assert!(
        text.contains(&format!("title: \"{rule}{title}\"\n")),
        "{text}"
    );
    let end = format!("  gamma\n{dashes}  alpha --> beta\n");
    assert!(text.ends_with(&end), "{text}");
    assert_eq!(told.contains("cannot settle"), open.is_some(), "{told}");
}

#[test]
fn a_cycle_rule_counts_tests_like_other_code() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [
        ("alpha", "alpha/lib.rs"),
        ("beta", "beta/lib.rs"),
        ("probe", "beta/tests/probe.rs"),
    ];
    let relations = vec![
        reference("alpha", "beta", "alpha/lib.rs", &[1, 2]),
        reference("probe", "alpha", "beta/tests/probe.rs", &[1]),
    ];
    snapshot(root, "after", &files, relations, &[]);
    let rules = policy(&["alpha", "beta"], &[]) + CIRCLES;
    fs::write(root.join("gosanja.toml"), &rules).expect("policy");
    let (text, _) = diagram(root, &["after", "--rule", "circles"]);
    assert!(
        text.ends_with("  alpha --> beta\n  beta -.-> alpha\n"),
        "{text}"
    );
    let without = rules.replace(
        "name = \"circles\"\n",
        "name = \"circles\"\nexclude-tests = true\n",
    );
    fs::write(root.join("gosanja.toml"), without).expect("policy");
    let (text, _) = diagram(root, &["after", "--rule", "circles"]);
    assert!(text.ends_with("  beta\n  alpha --> beta\n"), "{text}");
}
