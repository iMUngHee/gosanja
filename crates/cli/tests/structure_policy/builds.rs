use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::support::{
    DIRECTIONS, FILES, assert_status, gosanja, read_rows, reference, snapshot, update_manifest,
    write_rows,
};

fn select(dir: &Path, target: &str, features: &[&str]) {
    update_manifest(dir, |m| {
        m["schema"] = json!("0.11");
        let scope = &mut m["scopes"][0];
        for layer in ["build", "syntax", "calls"] {
            scope["layers"][layer] = json!("not-requested");
        }
        scope["adapter"] = json!({"name":"fixture","version":"1.0.0","contract":"0.9"});
        scope["context"] = json!({"target":target,"features":features});
    });
}

fn build(root: &Path, target: &str, code: Option<&str>, edges: Vec<Value>) -> PathBuf {
    let mut files = vec![FILES[0], FILES[1], FILES[3]];
    let mut gaps = Vec::new();
    if let Some(code) = code {
        gaps.push(
            json!({"gap":"skipped-file","layer":"base","file":"alpha/extra.rs",
                          "code":code,"src":"adapter:fixture/base"}),
        );
    } else {
        files.push(("extra", "alpha/extra.rs"));
    }
    let dir = snapshot(root, target, &files, edges, &gaps);
    select(&dir, target, &[]);
    dir
}

fn run(root: &Path, args: &[&str], expected: i32) -> String {
    let mut command = vec!["structure", "check"];
    command.extend_from_slice(args);
    let output = gosanja(root, &command);
    assert_status(&output, expected);
    if expected == 2 || expected == 3 {
        assert_eq!(output.stdout, b"");
        return String::from_utf8(output.stderr).expect("diagnostic");
    }
    String::from_utf8(output.stdout).expect("report")
}

#[test]
fn only_build_constraints_are_covered_and_permissions_are_checked_in_each_build() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    build(root, "one", Some("build-constraint"), vec![]);
    let two = build(
        root,
        "two",
        None,
        vec![reference("extra", "beta", "alpha/extra.rs", &[2])],
    );
    select(&two, "one", &["debug"]);
    run(root, &["one"], 4);
    let report = run(root, &["one", "--also", "two"], 0);
    assert!(report.contains("one with debug"));
    assert!(report.contains("beta -> alpha (test)"));
    assert!(!report.contains("alpha -> beta"));
    assert_eq!(report, run(root, &["two", "--also", "one"], 0));
    build(root, "other", Some("build-constraint"), vec![]);
    assert!(run(root, &["one", "--also", "other"], 4).contains("alpha/extra.rs"));
    build(root, "broken", Some("parse-failed"), vec![]);
    assert!(run(root, &["broken", "--also", "two"], 4).contains("parse-failed"));
    let policy = DIRECTIONS.replace("{ from = \"alpha\", to = \"beta\" }, ", "");
    fs::write(root.join("gosanja.toml"), policy).expect("stricter policy");
    let violation = run(root, &["broken", "--also", "two"], 1);
    let (_, build) = violation.split_once("one with debug").expect("build label");
    assert!(build.contains("alpha -> beta"));
    assert!(build.contains("alpha/extra.rs:3"));
}

#[test]
fn a_check_held_for_another_build_says_how_to_judge_it() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    build(root, "one", Some("build-constraint"), vec![]);
    build(root, "other", Some("build-constraint"), vec![]);
    build(root, "broken", Some("parse-failed"), vec![]);
    let review = gosanja(root, &["structure", "review", "one", "--brief"]);
    assert_status(&review, 4);
    for text in [
        run(root, &["one"], 4),
        run(root, &["one", "--also", "other"], 4),
        String::from_utf8(review.stdout).expect("review"),
    ] {
        let (_, steps) = text
            .split_once(": alpha/extra.rs\n")
            .expect("the first place");
        assert!(text.contains("  1 place is "), "{text}");
        assert!(!text.contains("With --previous"), "{text}");
        let steps: Vec<_> = steps.lines().take(2).collect();
        assert!(
            steps[0].contains("gosanja structure check --also"),
            "{text}"
        );
        assert!(steps[1].contains("selected-builds-only = true"), "{text}");
    }
    // Indexing another build does not repair a file that could not be parsed.
    assert!(!run(root, &["broken"], 4).contains("selected-builds-only"));
    // Such a snapshot cannot stand beside another build.
    let scip = build(root, "scip", Some("build-constraint"), vec![]);
    update_manifest(&scip, |m| {
        m["scopes"][0]
            .as_object_mut()
            .expect("scope")
            .remove("context");
    });
    let text = run(root, &["scip"], 4);
    assert!(!text.contains("--also"), "{text}");
    assert!(text.contains("selected-builds-only = true"), "{text}");
    let selected = DIRECTIONS.replace("[scope]", "[scope]\nselected-builds-only = true");
    fs::write(root.join("gosanja.toml"), selected).expect("policy");
    assert!(!run(root, &["one"], 0).contains("1 place is "));
}

#[test]
fn a_snapshot_with_several_scopes_gets_only_the_steps_that_help() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let partial = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/multi-language/expected-partial");
    let several = root.join("several");
    fs::create_dir(&several).expect("snapshot directory");
    for entry in fs::read_dir(partial).expect("fixture") {
        let entry = entry.expect("table");
        fs::copy(entry.path(), several.join(entry.file_name())).expect("copied table");
    }
    fs::write(
        root.join("gosanja.toml"),
        "format-version = 1\n[scope]\ninclude = [\"nested/\"]\n[[rule]]\nname = \"files\"\n\
         kind = \"allowed-dependencies\"\ngroup-by = \"file\"\nallowed = []\n",
    )
    .expect("policy");
    // The rule needs no syntax layer. The scope that failed to index holds it.
    let mut gaps = read_rows(&several, "gaps");
    gaps.retain(|gap| gap["layer"] != "syntax" && gap["gap"] != "opaque-region");
    for (table, rows) in [
        ("gaps", gaps.as_slice()),
        ("syntax", &[]),
        ("relations", &[]),
    ] {
        write_rows(&several, table, rows);
    }
    update_manifest(&several, |m| {
        assert_eq!(m["scopes"][2]["layers"]["base"], "failed");
        for scope in 0..3 {
            m["scopes"][scope]["layers"]["syntax"] = json!("not-requested");
        }
        m["counts"]["gaps"] = json!(gaps.len());
        m["counts"]["syntax"] = json!(0);
        m["counts"]["relations"] = json!(0);
    });
    let text = run(root, &["several"], 4);
    assert!(text.contains("adapter-index-failed nested"), "{text}");
    assert!(!text.contains("--layers"), "{text}");

    gaps.push(
        json!({"gap":"skipped-file","layer":"base","file":"nested/other.go","scope":"go@nested",
               "code":"build-constraint","src":"adapter:go/base"}),
    );
    write_rows(&several, "gaps", &gaps);
    update_manifest(&several, |m| m["counts"]["gaps"] = json!(gaps.len()));
    let text = run(root, &["several"], 4);
    assert!(text.contains(": nested/other.go\n"), "{text}");
    assert!(!text.contains("--also"), "{text}");
    assert!(text.contains("selected-builds-only = true"), "{text}");
}

#[test]
fn cycle_comparisons_pair_builds_by_selection_and_never_join_their_edges() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let policy = DIRECTIONS
        .split_once("[[rule]]")
        .expect("modules")
        .0
        .to_owned()
        + "[[rule]]\nname = \"cycles\"\nkind = \"no-cycle-regression\"\ngroup-by = \"module\"\nreference-site = \"all\"\nnon-increasing = [\"nodes-in-cycles\"]\n";
    fs::write(root.join("gosanja.toml"), policy).expect("policy");
    build(
        root,
        "one",
        Some("build-constraint"),
        vec![reference("alpha", "beta", "alpha/lib.rs", &[1])],
    );
    build(
        root,
        "two",
        None,
        vec![reference("beta", "alpha", "beta/lib.rs", &[1])],
    );
    let report = run(
        root,
        &[
            "one",
            "--also",
            "two",
            "--previous",
            "two",
            "--previous",
            "one",
        ],
        0,
    );
    assert_eq!(report.matches("observed cyclic nodes 0 -> 0").count(), 2);
    let cycle = build(
        root,
        "cycle",
        None,
        vec![
            reference("alpha", "beta", "alpha/lib.rs", &[1]),
            reference("beta", "alpha", "beta/lib.rs", &[2]),
        ],
    );
    select(&cycle, "two", &[]);
    let regression = run(
        root,
        &[
            "one",
            "--also",
            "cycle",
            "--previous",
            "two",
            "--previous",
            "one",
        ],
        1,
    );
    assert!(regression.contains("observed cyclic nodes 0 -> 2"));
    let held = run(root, &["one", "--previous", "one"], 4);
    assert!(
        held.contains("With --previous, add that build of the previous revision too."),
        "{held}"
    );
    // Whether the cycle is new depends on the file that only the previous snapshot left out.
    select(&cycle, "one", &[]);
    let older = run(root, &["cycle", "--previous", "one"], 4);
    assert!(
        older.contains("  1 place is not in this build of the previous revision: alpha/extra.rs\n"),
        "{older}"
    );
    let alone = run(root, &["one", "--also", "two"], 4);
    let step = "rule cycles compares two revisions\n    For each build, pass its snapshot of the earlier one with --previous.";
    assert_eq!(alone.matches(step).count(), 1, "{alone}");
    run(root, &["one", "--also", "two", "--previous", "one"], 2);
    build(root, "three", None, vec![]);
    run(
        root,
        &[
            "one",
            "--also",
            "two",
            "--previous",
            "one",
            "--previous",
            "three",
        ],
        3,
    );
}

#[test]
fn check_every_overlap_and_refuse_incompatible_inputs_before_output() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    build(root, "one", Some("build-constraint"), vec![]);
    build(root, "two", None, vec![]);
    let three = build(root, "three", None, vec![]);
    let mut files = read_rows(&three, "files");
    files[0]["sha256"] = json!("1".repeat(64));
    write_rows(&three, "files", &files);
    let diagnostic = run(root, &["one", "--also", "two", "--also", "three"], 3);
    assert!(diagnostic.contains("SHA-256") && diagnostic.contains("alpha/extra.rs"));
    run(root, &["one", "--also", "one"], 3);
    run(root, &["one", "--also", "two", "--format", "json"], 2);
    run(root, &["one", "--also", "two", "--timings"], 2);
    let extra = snapshot(root, "extra", FILES, vec![], &[]);
    select(&extra, "extra", &[]);
    let report = run(root, &["one", "--also", "extra"], 4);
    assert!(
        report.contains("warning: different source inventories"),
        "{report}"
    );
    assert!(report.contains("current one neither indexed nor reported skipping \"delta/lib.rs\""));
    assert!(
        report.contains("current extra neither indexed nor reported skipping \"alpha/extra.rs\"")
    );
    assert!(!report.contains("permissions with no use observed"));
    assert_eq!(report, run(root, &["extra", "--also", "one"], 4));
    let disjoint = snapshot(root, "disjoint", &[FILES[2]], vec![], &[]);
    select(&disjoint, "disjoint", &[]);
    assert!(run(root, &["one", "--also", "disjoint"], 3).contains("without a common indexed file"));
    update_manifest(&root.join("two"), |m| {
        m["scopes"][0]["adapter"]["version"] = json!("2");
    });
    assert!(run(root, &["one", "--also", "two"], 3).contains("adapter"));
}

#[test]
fn a_module_excluded_in_one_build_needs_a_document_in_another() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    let gap = json!({"gap":"skipped-file","layer":"base","file":"gamma/lib.rs",
        "code":"build-constraint","src":"adapter:fixture/base"});
    let one = snapshot(root, "one", &FILES[..2], vec![], &[gap]);
    select(&one, "one", &[]);
    let two = snapshot(root, "two", &[FILES[0], FILES[1], FILES[3]], vec![], &[]);
    select(&two, "two", &[]);
    run(root, &["one"], 4);
    run(root, &["one", "--also", "two"], 0);
    let typo = DIRECTIONS.replace("gamma/", "gammma/");
    fs::write(root.join("gosanja.toml"), typo).expect("policy");
    assert!(run(root, &["one", "--also", "two"], 4).contains("empty-group"));
}

#[test]
fn check_review_and_explain_refuse_different_recorded_builds() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    build(root, "one", None, vec![]);
    let two = build(root, "two", None, vec![]);
    for command in ["check", "review", "explain"] {
        let mut args = vec!["structure", command, "one", "--previous", "two"];
        if command == "explain" {
            args.push("alpha");
        }
        let refused = gosanja(root, &args);
        assert_status(&refused, 3);
        assert_eq!(refused.stdout, b"");
        assert!(String::from_utf8_lossy(&refused.stderr).contains("different builds"));
    }
    select(&two, "one", &["debug"]);
    run(root, &["one", "--previous", "two"], 3);
    update_manifest(&two, |m| {
        m["scopes"][0]
            .as_object_mut()
            .expect("scope")
            .remove("context");
    });
    let args = ["structure", "check", "one", "--previous", "two"];
    let result = gosanja(root, &args);
    assert_status(&result, 0);
    assert!(String::from_utf8_lossy(&result.stderr).contains("build context missing"));
    let timed = gosanja(
        root,
        &[
            "structure",
            "check",
            "one",
            "--previous",
            "two",
            "--timings",
        ],
    );
    assert_status(&timed, 0);
    serde_json::from_slice::<Value>(&timed.stderr).expect("one timing report");
    run(root, &["one", "--also", "two"], 3);
}

#[test]
fn a_composite_scope_matches_its_own_adapter_at_a_shared_path() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/multi-language");
    let result = gosanja(
        &root,
        &["structure", "check", "expected", "--previous", "expected"],
    );
    assert_status(&result, 0);
    assert_eq!(result.stderr, b"");
}

#[test]
fn identical_findings_share_their_build_list_but_distinct_sites_stay_separate() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    for (target, line) in [("one", 1), ("two", 1), ("three", 2)] {
        let mut edge = reference("beta", "alpha", "beta/lib.rs", &[line, line]);
        edge["sites"][1] = json!(["beta/lib.rs", line, 2, line, 3]);
        build(root, target, Some("build-constraint"), vec![edge]);
    }
    let report = run(root, &["two", "--also", "one", "--also", "three"], 1);
    assert_eq!(report.matches("alpha/extra.rs").count(), 1, "{report}");
    assert!(report.contains("in all 3 builds"), "{report}");
    assert!(report.contains("in one, two"), "{report}");
    assert_eq!(report.matches("beta/lib.rs:2").count(), 1);
    assert!(report.contains("beta/lib.rs:2 · 2 sites"));
    assert_eq!(report.matches("beta/lib.rs:3").count(), 1);
    assert_eq!(
        report,
        run(root, &["three", "--also", "two", "--also", "one"], 1)
    );
    let duplicate = run(root, &["one", "--also", "one"], 3);
    assert!(
        duplicate.contains("duplicate build selection one"),
        "{duplicate}"
    );
}

#[test]
fn a_guarded_region_needs_a_build_that_observed_the_whole_region() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    let snapshot_for = |target: &str, ranges: &[[u32; 4]]| {
        let gaps: Vec<_> = ranges
            .iter()
            .map(|range| {
                json!({
                    "gap":"skipped-file","layer":"base","file":"alpha/lib.rs",
                    "range":range,"code":"build-constraint","src":"adapter:fixture/base"
                })
            })
            .collect();
        let dir = snapshot(root, target, &[FILES[0], FILES[1], FILES[3]], vec![], &gaps);
        select(&dir, target, &[]);
    };
    snapshot_for("one", &[[1, 0, 3, 0], [5, 0, 6, 0]]);
    snapshot_for("two", &[[3, 0, 5, 0]]);
    snapshot_for("three", &[[2, 0, 3, 0]]);
    let single = run(root, &["one"], 4);
    assert!(single.contains("build one"));
    assert!(single.contains("alpha/lib.rs:2"));
    assert!(single.contains("alpha/lib.rs:6"));
    run(root, &["one", "--also", "two"], 0);
    run(root, &["one", "--also", "three"], 4);
    run(root, &["one", "--also", "three", "--also", "two"], 0);
    let limited = DIRECTIONS.replace("[scope]", "[scope]\nselected-builds-only = true");
    fs::write(root.join("gosanja.toml"), limited).expect("policy");
    assert!(run(root, &["one"], 0).contains("build-constraint"));
    build(root, "broken", Some("parse-failed"), vec![]);
    run(root, &["broken"], 4);
}

#[test]
fn a_file_in_no_module_is_named_once_for_the_builds_that_index_it() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let policy = DIRECTIONS.replace("alpha/", "alpha/lib.rs");
    fs::write(root.join("gosanja.toml"), &policy).expect("policy");
    build(root, "one", Some("build-constraint"), vec![]);
    build(root, "two", None, vec![]);
    build(root, "three", None, vec![]);
    let text = run(root, &["one", "--also", "two", "--also", "three"], 0);
    assert_eq!(
        text.matches("unassigned-file alpha/extra.rs").count(),
        1,
        "{text}"
    );
    assert!(text.contains("rule directions · in three, two"), "{text}");
    assert_eq!(
        text,
        run(root, &["three", "--also", "two", "--also", "one"], 0)
    );
    let exclude = policy.replace(
        "test-site-pattern = '(^|/)tests/'",
        "exclude-tests = true\ntest-site-pattern = 'extra[.]rs$'",
    );
    fs::write(root.join("gosanja.toml"), exclude).expect("policy");
    let text = run(root, &["one", "--also", "two"], 0);
    assert!(!text.contains("unassigned-file"), "{text}");
}
