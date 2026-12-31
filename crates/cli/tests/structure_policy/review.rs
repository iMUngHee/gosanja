use std::fs;
use std::path::Path;

use super::support::{
    CYCLES, DIRECTIONS, FILES, assert_status, check, gosanja, reference, snapshot, update_manifest,
};

fn review(root: &Path, args: &[&str], code: i32) -> String {
    let mut command = vec!["structure", "review", "after"];
    command.extend_from_slice(args);
    let output = gosanja(root, &command);
    assert_status(&output, code);
    String::from_utf8(output.stdout).expect("text review")
}

#[test]
fn review_requires_one_owner_inside_scope_and_respects_test_exclusions() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let mut files = FILES.to_vec();
    files.push(("helper", "tests/helper.rs"));
    let after = snapshot(root, "after", &files, vec![], &[]);
    let policy = DIRECTIONS.replace("reference-site", "exclude-tests = true\nreference-site");
    fs::write(root.join("gosanja.toml"), &policy).expect("policy");
    check(root, &after, None, 0);
    let out = review(root, &[], 1);
    assert!(out.contains("unassigned-file delta/lib.rs"));
    assert!(!out.contains("tests/helper.rs"));
    snapshot(root, "before", &[FILES[0], FILES[1], FILES[3]], vec![], &[]);
    assert!(
        review(root, &["--previous", "before"], 1)
            .contains("delta/lib.rs · path absent from previous index")
    );
    assert!(
        review(root, &["--previous", "after"], 1)
            .contains("delta/lib.rs · path also indexed previously")
    );
    let scoped = policy.replace("[scope]", "[scope]\nexclude = [\"delta/\"]");
    fs::write(root.join("gosanja.toml"), &scoped).expect("scope");
    review(root, &[], 0);
    let overlapping = scoped.replace("[\"alpha/\"]", "[\"alpha/\", \"beta/\"]");
    fs::write(root.join("gosanja.toml"), overlapping).expect("multiple owners");
    assert!(review(root, &[], 1).contains("overlapping-groups beta/lib.rs"));
}

#[test]
fn review_shows_the_cycle_that_moved_when_totals_tie_and_holds_incomparable_inputs() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), CYCLES).expect("policy");
    let before = snapshot(
        root,
        "before",
        FILES,
        vec![
            reference("alpha", "beta", "alpha/lib.rs", &[1]),
            reference("beta", "alpha", "beta/lib.rs", &[1]),
        ],
        &[],
    );
    let after = snapshot(
        root,
        "after",
        FILES,
        vec![
            reference("gamma", "delta", "gamma/lib.rs", &[2]),
            reference("delta", "gamma", "delta/lib.rs", &[3]),
        ],
        &[],
    );
    check(root, &after, Some(&before), 0);
    let out = review(root, &["--previous", "before"], 1);
    assert!(
        out.contains("1 new mutually reachable pair · 1 pair no longer observed"),
        "{out}"
    );
    assert!(out.contains("delta/lib.rs:4"));
    assert!(out.contains("gamma/lib.rs:3"));
    review(root, &[], 4);
    update_manifest(&before, |manifest| {
        manifest["scopes"][0]["indexers"][0]["version"] = serde_json::json!("2.0.0");
    });
    let out = review(root, &["--previous", "before"], 4);
    assert!(out.contains("cannot be compared"));
    assert!(!out.contains("no longer observed"), "{out}");
}

#[test]
fn splitting_an_existing_cycle_does_not_introduce_mutual_pairs() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), CYCLES).expect("policy");
    let ring = vec![
        reference("alpha", "beta", "alpha/lib.rs", &[1]),
        reference("beta", "gamma", "beta/lib.rs", &[1]),
        reference("gamma", "delta", "gamma/lib.rs", &[1]),
        reference("delta", "alpha", "delta/lib.rs", &[1]),
    ];
    let halves = vec![
        reference("alpha", "beta", "alpha/lib.rs", &[1]),
        reference("beta", "alpha", "beta/lib.rs", &[1]),
        reference("gamma", "delta", "gamma/lib.rs", &[1]),
        reference("delta", "gamma", "delta/lib.rs", &[1]),
    ];
    snapshot(root, "before", FILES, ring, &[]);
    snapshot(root, "after", FILES, halves, &[]);
    for args in [
        &["--previous", "before"][..],
        &["--previous", "before", "--brief"],
    ] {
        let out = review(root, args, 0);
        assert!(
            out.contains("0 new mutually reachable pairs · 4 pairs no longer observed"),
            "{out}"
        );
    }
    let same = review(root, &["--previous", "after", "--brief"], 0);
    assert!(!same.contains("no longer observed"), "{same}");
    let merged = gosanja(
        root,
        &["structure", "review", "before", "--previous", "after"],
    );
    assert_status(&merged, 1);
    let out = String::from_utf8_lossy(&merged.stdout);
    assert!(out.contains("4 new mutually reachable pairs"));
    assert!(!out.contains("no longer observed"), "{out}");
}

#[test]
fn review_separates_policy_relaxation_from_changed_evidence_and_held_basis() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [FILES[0], FILES[1], FILES[3]];
    let mut relation = reference("beta", "alpha", "beta/lib.rs", &[1, 1, 3, 5]);
    relation["sites"][1] = serde_json::json!(["beta/lib.rs", 1, 2, 1, 3]);
    let after = snapshot(root, "after", &files, vec![relation], &[]);
    fs::write(root.join("old.toml"), DIRECTIONS).expect("previous");
    let wide = DIRECTIONS.replace(", scope = \"test\"", "");
    fs::write(root.join("gosanja.toml"), &wide).expect("policy");
    check(root, &after, None, 0);
    review(root, &[], 0);
    let args = ["--previous-config", "old.toml"];
    let out = review(root, &args, 1);
    assert!(out.contains("newly permitted beta -> alpha (production)"));
    assert!(out.contains("4 references"));
    assert!(out.contains("beta/lib.rs:2 · 2 sites"));
    assert!(out.contains("1 more site"));
    assert!(out.contains("beta/lib.rs:4"));
    fs::write(root.join("old.toml"), &wide).expect("same");
    review(root, &args, 0);
    fs::write(root.join("old.toml"), wide.replace("\"all\"", "\"first\"")).expect("basis");
    assert!(review(root, &args, 4).contains("basis changed"));
    fs::write(
        root.join("old.toml"),
        wide.replace("directions", "old-rule"),
    )
    .expect("renamed");
    let out = review(root, &args, 4);
    assert!(out.contains("removed rule old-rule"));
    assert!(out.contains("directions · added rule"));
}

#[test]
fn review_rejects_json_and_other_commands_reject_previous_config() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    review(root, &["--format", "json"], 2);
    for action in ["check", "explain"] {
        let out = gosanja(
            root,
            &[
                "structure",
                action,
                "unknown",
                "--previous-config",
                "old.toml",
            ],
        );
        assert_status(&out, 2);
    }
}

#[test]
fn a_permission_widened_to_production_with_only_test_references_is_unused() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [FILES[0], ("beta", "beta/tests/only.rs"), FILES[3]];
    snapshot(
        root,
        "after",
        &files,
        vec![reference("beta", "alpha", "beta/tests/only.rs", &[1])],
        &[],
    );
    fs::write(root.join("old.toml"), DIRECTIONS).expect("previous");
    let wide = DIRECTIONS.replace(r#", scope = "test""#, "");
    fs::write(root.join("gosanja.toml"), &wide).expect("policy");
    let out = review(root, &["--previous-config", "old.toml"], 0);
    assert!(out.contains("new permission beta -> alpha (production) · no use observed"));
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("narrow");
    fs::write(root.join("old.toml"), wide).expect("wide");
    review(root, &["--previous-config", "old.toml"], 0);
}

#[test]
fn review_keeps_ordinary_violations_and_refuses_bad_previous_policies_before_output() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    snapshot(
        root,
        "after",
        &[FILES[0], FILES[1], FILES[3]],
        vec![reference("gamma", "alpha", "gamma/lib.rs", &[2])],
        &[],
    );
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    assert!(review(root, &[], 1).contains("gamma/lib.rs:3"));
    let args = ["--previous-config", "old.toml"];
    assert_eq!(review(root, &args, 3), "");
    fs::write(root.join("old.toml"), "broken").expect("bad policy");
    assert_eq!(review(root, &args, 2), "");
}

#[test]
fn observed_relaxation_takes_precedence_over_an_unrelated_gap() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [FILES[0], FILES[1], FILES[3]];
    let gap = serde_json::json!({"gap":"source-unavailable","file":"beta/missing.rs","src":"scip:fixture"});
    let after = snapshot(
        root,
        "after",
        &files,
        vec![reference("beta", "alpha", "beta/lib.rs", &[1])],
        &[gap],
    );
    fs::write(root.join("old.toml"), DIRECTIONS).expect("previous");
    fs::write(
        root.join("gosanja.toml"),
        DIRECTIONS.replace(", scope = \"test\"", ""),
    )
    .expect("policy");
    let out = review(root, &["--previous-config", "old.toml"], 1);
    assert!(out.contains("newly permitted beta -> alpha (production)"));
    fs::write(root.join("gosanja.toml"), CYCLES).expect("policy");
    check(root, &after, Some(&after), 4);
    assert!(review(root, &["--previous", "after"], 4).contains("mutual pairs held"));
}

#[test]
fn cycle_coverage_uses_the_rules_placement_basis() {
    use super::support::WORKSPACE;
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let after = snapshot(
        root,
        "after",
        &[FILES[0], FILES[1], ("alpha_extra", "examples/demo.rs")],
        vec![],
        &[],
    );
    let modules = WORKSPACE.split("[[rule]]").next().unwrap();
    let cycles = CYCLES.split_once("[[rule]]").unwrap().1;
    let policy = format!("{modules}[[rule]]{cycles}");
    let args = ["--previous", "after"];
    fs::write(
        root.join("gosanja.toml"),
        policy.replace("\"file\"", "\"module\""),
    )
    .expect("policy");
    assert!(review(root, &args, 1).contains("mutual pairs held"));
    fs::write(
        root.join("gosanja.toml"),
        policy.replace("\"file\"", "\"workspace-package\""),
    )
    .expect("policy");
    check(root, &after, Some(&after), 0);
    assert!(review(root, &args, 0).contains("0 new mutually reachable pairs"));
}

#[test]
fn widening_test_permission_cannot_prove_production_use_without_syntax() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let old = DIRECTIONS.replace(
        "test-site-pattern",
        "test-attribute-pattern = 'test-marker'\ntest-site-pattern",
    );
    let after = snapshot(
        root,
        "after",
        &[FILES[0], FILES[1], FILES[3]],
        vec![reference("beta", "alpha", "beta/lib.rs", &[2])],
        &[],
    );
    fs::write(root.join("gosanja.toml"), &old).expect("old policy");
    check(root, &after, None, 4);
    fs::write(root.join("old.toml"), &old).expect("previous");
    fs::write(
        root.join("gosanja.toml"),
        old.replace(", scope = \"test\"", ""),
    )
    .expect("policy");
    let args = ["--previous-config", "old.toml"];
    assert!(review(root, &args, 4).contains("permission comparison held beta -> alpha"));
}

#[test]
fn required_files_expose_scope_and_index_omissions_without_filtering_other_violations() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let mut files = FILES.to_vec();
    files.push(("test", "tests/helper.rs"));
    files.push(("other", "other/lib.rs"));
    snapshot(root, "after", &files, vec![], &[]);
    let policy = DIRECTIONS
        .replace("include = [\".\"]", "include = [\"alpha/\", \"beta/\", \"gamma/\", \"delta/\", \"tests/\"]\nexclude = [\"delta/\"]")
        .replace("reference-site", "exclude-tests = true\nreference-site");
    fs::write(root.join("gosanja.toml"), &policy).unwrap();
    review(root, &[], 0);
    let out = review(
        root,
        &[
            "--require-file",
            "alpha/lib.rs",
            "--require-file",
            "alpha/lib.rs",
        ],
        0,
    );
    assert_eq!(out.matches("required alpha/lib.rs").count(), 1);
    for (file, reason, code) in [
        ("other/lib.rs", "not-included", 1),
        ("delta/lib.rs", "excluded", 1),
        ("tests/helper.rs", "excluded by all rules", 1),
        ("gamma/missing.rs", "not indexed", 4),
    ] {
        let out = review(root, &["--require-file", file], code);
        assert!(
            out.contains(&format!("required {file} · {reason}")),
            "{out}"
        );
    }
    let mixed = review(
        root,
        &[
            "--require-file",
            "gamma/missing.rs",
            "--require-file",
            "delta/lib.rs",
            "--brief",
        ],
        1,
    );
    assert!(
        mixed.contains("not indexed") && mixed.contains("excluded"),
        "{mixed}"
    );
    for invalid in ["", "/tmp/a", "../a.rs", "alpha/", "./alpha/lib.rs", "a\nb"] {
        let bad = gosanja(
            root,
            &["structure", "review", "after", "--require-file", invalid],
        );
        assert_status(&bad, 2);
        assert_eq!(bad.stdout, b"");
    }
    fs::write(root.join("gosanja.toml"), DIRECTIONS).unwrap();
    let out = review(root, &["--require-file", "alpha/lib.rs", "--brief"], 1);
    assert!(out.contains("unassigned-file delta/lib.rs"), "{out}");
}

#[test]
fn brief_review_keeps_rule_evidence_and_holds_but_skips_inventory() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    snapshot(
        root,
        "after",
        &[FILES[0], FILES[1], FILES[3]],
        vec![reference("beta", "alpha", "beta/lib.rs", &[2])],
        &[],
    );
    fs::write(root.join("gosanja.toml"), DIRECTIONS).unwrap();
    let brief = review(root, &["--brief", "--require-file", "alpha/lib.rs"], 1);
    assert!(
        brief.contains("forbidden-dependency") && brief.contains("beta/lib.rs:3"),
        "{brief}"
    );
    assert!(!brief.contains("allowed alpha -> beta"), "{brief}");
    assert!(review(root, &[], 1).contains("allowed alpha -> beta"));
    fs::write(root.join("gosanja.toml"), CYCLES).unwrap();
    let held = review(root, &["--brief", "--require-file", "beta/lib.rs"], 4);
    assert!(held.contains("previous snapshot required"), "{held}");
}

#[test]
fn required_files_use_observed_package_membership_and_any_applicable_rule() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let workspace = super::support::WORKSPACE;
    fs::write(root.join("gosanja.toml"), workspace).unwrap();
    snapshot(
        root,
        "after",
        &[FILES[0], FILES[1], ("omitted", "alpha/other.rs")],
        vec![],
        &[],
    );
    let file = ["--require-file", "alpha/other.rs"];
    let held = review(root, &file, 4);
    assert!(
        held.contains("required alpha/other.rs · no observed group"),
        "{held}"
    );
    let mixed = format!(
        "{workspace}\n[[rule]]\nname = \"by-path\"\nkind = \"allowed-dependencies\"\ngroup-by = \"module\"\nallowed = []\n"
    );
    fs::write(root.join("gosanja.toml"), mixed).unwrap();
    let out = review(root, &file, 0);
    assert!(
        out.contains("required alpha/other.rs · indexed and placed"),
        "{out}"
    );
    let denied = gosanja(
        root,
        &[
            "structure",
            "check",
            "after",
            "--require-file",
            "alpha/lib.rs",
        ],
    );
    assert_status(&denied, 2);
}

#[test]
fn a_file_row_alone_does_not_confirm_indexing_a_required_document() {
    use super::support::{read_rows, write_rows};

    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let after = snapshot(root, "after", &FILES[..2], vec![], &[]);
    fs::write(root.join("gosanja.toml"), DIRECTIONS).unwrap();
    let mut files = read_rows(&after, "files");
    let first = files.first_mut().unwrap().as_object_mut().unwrap();
    first.remove("language");
    let mut site = first.clone();
    site.insert("path".into(), "gamma/site.rs".into());
    files.push(site.into());
    write_rows(&after, "files", &files);
    update_manifest(&after, |manifest| {
        manifest["counts"]["files"] = files.len().into();
    });

    review(root, &["--require-file", "alpha/lib.rs"], 0);
    let out = review(root, &["--require-file", "gamma/site.rs", "--brief"], 4);
    assert!(
        out.contains("required gamma/site.rs · indexing not confirmed"),
        "{out}"
    );
}

#[test]
fn unobserved_sources_are_listed_individually_without_holding_judgment() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let skip = |file: &str, code: &str| serde_json::json!({"gap":"skipped-file","layer":"base","file":file,"code":code,"src":"adapter:fixture/base"});
    let files = [FILES[0], FILES[1], FILES[3]];
    let after = snapshot(
        root,
        "after",
        &files,
        vec![],
        &[
            skip("alpha/extra.rs", "unobserved-source"),
            skip("alpha/lib.rs", "unobserved-source"),
            skip("alpha/next.rs", "unobserved-source"),
            skip("other/missing.rs", "unobserved-source"),
            skip("outside.rs", "unobserved-source"),
        ],
    );
    let policy = DIRECTIONS.replace("[scope]", "[scope]\nexclude = [\"outside.rs\"]");
    fs::write(root.join("gosanja.toml"), policy).unwrap();
    check(root, &after, None, 0);
    let brief = review(root, &["--brief"], 0);
    for file in ["alpha/extra.rs", "alpha/next.rs", "other/missing.rs"] {
        assert!(brief.contains(file), "{brief}");
    }
    assert!(!brief.contains("outside.rs"));
    assert!(!brief.contains("    alpha/lib.rs"), "{brief}");
    snapshot(
        root,
        "earlier",
        &files,
        vec![],
        &[skip("alpha/extra.rs", "unobserved-source")],
    );
    let compared = review(root, &["--brief", "--previous", "earlier"], 0);
    assert!(!compared.contains("alpha/extra.rs"), "{compared}");
    assert!(compared.contains("alpha/next.rs"), "{compared}");
    assert!(compared.contains("1 already listed"), "{compared}");
    assert!(review(root, &["--previous", "earlier"], 0).contains("alpha/extra.rs"));
    assert!(review(root, &["--require-file", "alpha/extra.rs"], 4).contains("not indexed"));
    let before = snapshot(
        root,
        "before",
        &files,
        vec![],
        &[skip("alpha/code.rs", "included-source")],
    );
    check(root, &before, None, 4);
    fs::write(root.join("gosanja.toml"), CYCLES).unwrap();
    check(root, &after, Some(&after), 0);
}

#[test]
fn a_specific_skip_explains_an_unobserved_source_without_lifting_the_hold() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), DIRECTIONS).unwrap();
    let gaps = ["build-constraint", "unobserved-source"].map(|code| {
        serde_json::json!({"gap":"skipped-file","layer":"base","file":"alpha/other.rs","code":code,"src":"adapter:fixture/base"})
    });
    snapshot(
        root,
        "after",
        &[FILES[0], FILES[1], FILES[3]],
        vec![],
        &gaps,
    );
    let brief = review(root, &["--brief"], 4);
    assert!(!brief.contains("not accounted for"), "{brief}");
}
