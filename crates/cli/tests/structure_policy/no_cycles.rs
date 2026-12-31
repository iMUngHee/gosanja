//! A rule that refuses any cycle, without a previous snapshot.
use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use super::support::{
    FILES, WORKSPACE, assert_status, check, check_report, explain, gosanja, key, path_text,
    read_rows, refer_to_unplaced, reference, snapshot, update_manifest, write_rows,
};

const POLICY: &str = r#"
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
name = "delta"
paths = ["delta/"]
[[module]]
name = "gamma"
paths = ["gamma/"]
[[rule]]
name = "layers"
kind = "no-cycles"
group-by = "module"
"#;

fn uses(pairs: &[(&str, &str)]) -> Vec<Value> {
    pairs
        .iter()
        .map(|&(from, to)| reference(from, to, &format!("{from}/lib.rs"), &[1]))
        .collect()
}

fn setup(root: &Path, name: &str, pairs: &[(&str, &str)], gaps: &[Value]) -> std::path::PathBuf {
    fs::write(root.join("gosanja.toml"), POLICY).expect("policy");
    snapshot(root, name, FILES, uses(pairs), gaps)
}

fn missing(file: &str) -> Value {
    json!({"gap":"source-unavailable","file":file,"src":"scip:fixture"})
}

#[test]
fn a_cycle_is_a_violation_with_its_members_and_a_short_way_around() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let ring = [
        ("alpha", "beta"),
        ("beta", "gamma"),
        ("gamma", "delta"),
        ("delta", "alpha"),
        ("gamma", "beta"),
    ];
    let current = setup(root, "current", &ring, &[]);
    let report = check_report(root, &current, None, 1, Some("check-no-cycles.json"));
    assert_eq!(report["format-version"], 4);
    assert_eq!(report["schema"], "0.4");
    let rule = &report["rules"][0];
    assert_eq!(rule["kind"], "no-cycles");
    assert!(rule.get("comparison").is_none());
    assert!(rule.get("allowed").is_none());
    let violations = rule["violations"].as_array().expect("violations");
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0]["kind"], "cycle");
    assert_eq!(
        violations[0]["members"],
        json!(["alpha", "beta", "delta", "gamma"])
    );
    let way: Vec<_> = violations[0]["cycle"]
        .as_array()
        .expect("a way around")
        .iter()
        .map(|edge| (edge["from"].as_str(), edge["to"].as_str()))
        .collect();
    assert_eq!(
        way,
        [(Some("beta"), Some("gamma")), (Some("gamma"), Some("beta"))]
    );

    let output = gosanja(root, &["structure", "check", path_text(&current)]);
    assert_status(&output, 1);
    let text = String::from_utf8(output.stdout).expect("UTF-8");
    for line in [
        "  cycle of 4: alpha, beta, delta, gamma",
        "    beta -> gamma (all)",
        "      beta/lib.rs:2",
        "    gamma -> beta (all)",
        "    To see which single directions split one, run gosanja structure cycles with --rule.",
    ] {
        assert!(text.lines().any(|l| l == line), "{line:?} not in:\n{text}");
    }
}

#[test]
fn directions_one_way_pass_without_a_previous_snapshot() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = setup(
        root,
        "current",
        &[("alpha", "beta"), ("beta", "gamma"), ("alpha", "gamma")],
        &[],
    );
    let report = check(root, &current, None, 0);
    assert_eq!(report["rules"][0]["violations"], json!([]));
    assert_eq!(report["rules"][0]["coverage"]["held"]["count"], 0);
    let older = setup(root, "older", &[], &[]);
    assert_eq!(check(root, &current, Some(&older), 0)["format-version"], 4);
}

#[test]
fn missing_evidence_holds_the_rule_only_where_it_could_close_a_cycle() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let chain = [("alpha", "beta"), ("beta", "gamma")];
    let moved = json!({"gap":"position-out-of-range", "file":"alpha/lib.rs", "count":1,
                       "src":"scip:fixture"});
    for (name, gap, unplaced, code) in [
        // A file that was not read can use anything and be used by anything.
        ("unread", Some(missing("delta/lost.rs")), &[][..], 4),
        // What lost its position can be a definition that another module uses.
        ("moved", Some(moved), &[], 4),
        // Alpha can use anything, and nothing uses alpha.
        ("first", None, &["alpha"], 0),
        // Gamma can use anything, and alpha leads to it.
        ("last", None, &["gamma"], 4),
        ("two", None, &["alpha", "delta"], 4),
    ] {
        let current = setup(root, name, &chain, gap.as_slice());
        let files: Vec<_> = unplaced.iter().map(|m| format!("{m}/lib.rs")).collect();
        let from: Vec<_> = unplaced
            .iter()
            .zip(&files)
            .map(|(&module, file)| (module, file.as_str()))
            .collect();
        refer_to_unplaced(&current, &from);
        let report = check(root, &current, None, code);
        let held = &report["rules"][0]["coverage"]["held"];
        assert_eq!(held["count"] != 0, code == 4, "{name}: {held}");
    }
}

#[test]
fn a_cycle_is_a_violation_whatever_else_is_missing() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = setup(
        root,
        "current",
        &[("alpha", "beta"), ("beta", "alpha")],
        &[missing("delta/lost.rs")],
    );
    let report = check(root, &current, None, 1);
    assert_ne!(report["rules"][0]["coverage"]["held"]["count"], 0);

    // Nothing outside the cycle leads to beta, so what else beta uses cannot make it larger.
    let current = setup(
        root,
        "settled",
        &[("alpha", "beta"), ("beta", "alpha"), ("beta", "gamma")],
        &[],
    );
    refer_to_unplaced(&current, &[("beta", "beta/lib.rs")]);
    let report = check(root, &current, None, 1);
    assert_eq!(report["rules"][0]["coverage"]["held"]["count"], 0);
}

#[test]
fn an_unresolved_package_reference_can_close_a_cycle() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let policy = WORKSPACE
        .replace("allowed-dependencies", "no-cycles")
        .replace("allowed = [{ from = \"alpha\", to = \"beta\" }]\n", "");
    let current = snapshot(
        root,
        "current",
        &FILES[..2],
        uses(&[("alpha", "beta")]),
        &[],
    );
    fs::write(root.join("gosanja.toml"), policy).expect("policy");
    let report = check(root, &current, None, 0);
    assert!(report["rules"][0].get("workspace").is_none());

    write_rows(
        &current,
        "externals",
        &[
            ("alpha", "other"),
            ("alpha", "pending"),
            ("beta", "pending"),
        ]
        .map(|(name, item)| {
            json!({"key":format!("cargo:{name}:{item}()."),
                "symbol":format!("fixture cargo {name} 1.0.0 {item}()."),
                "package":{"manager":"cargo","name":name,"version":"1.0.0"},
                "src":"scip:fixture"})
        }),
    );
    let mut relations = read_rows(&current, "relations");
    // The one from alpha adds nothing to a direction that is already there. The policy selects the
    // first site of each relation.
    for (from, to, item, lines) in [
        ("alpha", "beta", "pending", &[3][..]),
        ("beta", "alpha", "other", &[5, 8]),
        ("beta", "alpha", "pending", &[3]),
    ] {
        let mut unresolved = reference(from, to, &format!("{from}/lib.rs"), lines);
        unresolved["to"] = json!(format!("cargo:{to}:{item}()."));
        relations.push(unresolved);
    }
    write_rows(&current, "relations", &relations);
    update_manifest(&current, |m| {
        m["counts"]["relations"] = json!(4);
        m["counts"]["externals"] = json!(3);
    });
    assert_status(&gosanja(root, &["validate", path_text(&current)]), 0);
    let report = check(root, &current, None, 4);
    assert_eq!(report["rules"][0]["coverage"]["held"]["count"], 1);
    assert_eq!(
        report["rules"][0]["coverage"]["held"]["pairs"],
        json!([{"from":"beta","to":"alpha","scope":"all"}])
    );
    let cause = json!([{
        "reason":"unresolved-external-reference",
        "path":"beta/lib.rs",
        "line":4,
        "occurrences":2,
        "groups":["beta", "alpha"]
    }]);
    assert_eq!(report["rules"][0]["coverage"]["notes"], cause);
    let text = gosanja(root, &["structure", "check", path_text(&current)]);
    assert!(
        String::from_utf8_lossy(&text.stdout).contains(
            "unresolved-external-reference beta/lib.rs:4 [beta, alpha] · 2 occurrences\n"
        )
    );
    for subject in ["alpha", "beta/lib.rs"] {
        let report = explain(root, &current, subject);
        assert_eq!(report["status"], "indeterminate", "{subject}");
        assert_eq!(report["rules"][0]["coverage"]["notes"], cause, "{subject}");
    }
}

#[test]
fn an_explanation_shows_the_cycles_of_its_subject() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = setup(
        root,
        "current",
        &[
            ("alpha", "beta"),
            ("beta", "alpha"),
            ("beta", "gamma"),
            ("gamma", "beta"),
            ("delta", "alpha"),
        ],
        &[],
    );
    let gamma = explain(root, &current, "gamma");
    assert_eq!(gamma["format-version"], 4);
    assert_eq!(gamma["status"], "violation");
    // The way around that is shown need not lead through the subject.
    assert_eq!(
        gamma["rules"][0]["violations"][0]["members"],
        json!(["alpha", "beta", "gamma"])
    );
    let delta = explain(root, &current, "delta");
    assert_eq!(delta["rules"][0]["violations"], json!([]));
    assert_eq!(delta["status"], "no-observed-violations");
}

/// Adds a reference to something that two modules both declare.
fn refer_to_either(root: &Path, current: &Path, from: &str, modules: [&str; 2]) {
    let mut entities = read_rows(current, "entities");
    let mut shared = entities[0].clone();
    let sites = modules.map(
        |module| json!({"file":format!("{module}/lib.rs"), "name":[9,0,9,1], "src":"scip:fixture"}),
    );
    shared["key"] = json!(key("zz"));
    shared["symbol"] = json!("fixture cargo zz 1.0.0 zz().");
    shared.as_object_mut().expect("entity").remove("def");
    shared["decls"] = json!(sites);
    entities.push(shared);
    write_rows(current, "entities", &entities);
    let mut relations = read_rows(current, "relations");
    relations.push(reference(from, "zz", &format!("{from}/lib.rs"), &[2]));
    relations.sort_by_key(|row| [&row["from"], &row["to"]].map(ToString::to_string));
    write_rows(current, "relations", &relations);
    update_manifest(current, |m| {
        m["counts"]["entities"] = json!(entities.len());
        m["counts"]["relations"] = json!(relations.len());
    });
    assert_status(&gosanja(root, &["validate", path_text(current)]), 0);
}

#[test]
fn an_observed_direction_is_not_held() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = setup(
        root,
        "current",
        &[("alpha", "beta"), ("delta", "alpha")],
        &[],
    );
    refer_to_either(root, &current, "alpha", ["beta", "delta"]);
    let report = check(root, &current, None, 4);
    let held = &report["rules"][0]["coverage"]["held"];
    assert_eq!(held["count"], 1);
    assert_eq!(
        held["pairs"],
        json!([{"from":"alpha","to":"delta","scope":"all"}])
    );
}

#[test]
fn an_explanation_is_held_when_a_cycle_could_close_around_its_subject() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = setup(
        root,
        "current",
        &[("alpha", "beta"), ("beta", "gamma")],
        &[],
    );
    refer_to_either(root, &current, "gamma", ["alpha", "delta"]);

    let report = check(root, &current, None, 4);
    assert_eq!(report["rules"][0]["coverage"]["held"]["count"], 2);
    for (subject, status, held) in [
        ("alpha", "indeterminate", 2),
        // No direction in doubt touches beta. The cycle would hold it all the same.
        ("beta", "indeterminate", 2),
        ("gamma", "indeterminate", 2),
        // A direction to delta can be there, and none leads on from delta.
        ("delta", "no-observed-violations", 0),
    ] {
        let report = explain(root, &current, subject);
        assert_eq!(report["status"], status, "{subject}");
        let count = &report["rules"][0]["coverage"]["held"]["count"];
        assert_eq!(*count, json!(held), "{subject}");
    }
}

#[test]
fn tests_and_excluded_kinds_make_no_cycle_when_the_rule_leaves_them_out() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = setup(
        root,
        "current",
        &[("alpha", "beta"), ("beta", "alpha")],
        &[],
    );
    check(root, &current, None, 1);
    for setting in [
        "exclude-tests = true\ntest-site-pattern = '^beta/'\n",
        "exclude-target-kinds = [\"rust:function\"]\n",
    ] {
        fs::write(root.join("gosanja.toml"), format!("{POLICY}{setting}")).expect("policy");
        check(root, &current, None, 0);
    }
}

#[test]
fn settings_of_the_other_kinds_are_refused() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    for (setting, message) in [
        (
            "allowed = []",
            "rule \"layers\": allowed belongs to allowed-dependencies",
        ),
        (
            "non-increasing = [\"nodes-in-cycles\"]",
            "rule \"layers\": non-increasing belongs to no-cycle-regression",
        ),
    ] {
        fs::write(root.join("gosanja.toml"), format!("{POLICY}{setting}\n")).expect("policy");
        let output = gosanja(root, &["structure", "check", "unread"]);
        assert_status(&output, 2);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(message), "{stderr}");
    }
}

#[test]
fn the_other_commands_read_the_rule() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = setup(
        root,
        "current",
        &[("alpha", "beta"), ("beta", "alpha"), ("beta", "gamma")],
        &[],
    );
    let run = |command: &str, args: &[&str], code| {
        let mut all = vec!["structure", command, path_text(&current)];
        all.extend(args);
        let output = gosanja(root, &all);
        assert_status(&output, code);
        String::from_utf8(output.stdout).expect("UTF-8")
    };
    assert!(run("review", &[], 1).contains("cycle of 2: alpha, beta"));
    let declared = gosanja(
        root,
        &["structure", "explain", "--config-only", "beta/new.rs"],
    );
    assert_status(&declared, 0);
    let declared = String::from_utf8(declared.stdout).expect("UTF-8");
    assert!(
        declared.ends_with("layers · module\n  membership: beta\n  refuses every cycle\n"),
        "{declared}"
    );
    let grown = POLICY.replace("no-cycles", "no-cycle-regression")
        + "non-increasing = [\"nodes-in-cycles\"]\n";
    fs::write(root.join("gosanja.toml"), grown).expect("policy");
    let declared = gosanja(
        root,
        &["structure", "explain", "--config-only", "beta/new.rs"],
    );
    let declared = String::from_utf8(declared.stdout).expect("UTF-8");
    assert!(
        declared.ends_with("  refuses more cycles than a previous snapshot has\n"),
        "{declared}"
    );
    fs::write(root.join("gosanja.toml"), POLICY).expect("policy");
    assert!(run("cycles", &["--rule", "layers"], 0).contains("Removing either direction ends it"));
    let diagram = run("diagram", &[], 0);
    assert!(diagram.contains("beta --> alpha"), "{diagram}");
    assert!(diagram.contains("alpha -.-> beta"), "{diagram}");
}
