use std::fs;

use serde_json::{Value, json};

use crate::fixture::{
    ADDED, ADDED_PATH, DOUBLED_TEST, Fixture, PATH, SINGLE_TEST, commit, entity, entry, git,
    reference, reference_comparison, snapshot, update_route_snapshot, write_rows,
};

#[test]
fn line_history_and_deletion() {
    let f = Fixture::new();
    let (_, value) = f.run(&f.new);
    let git_version = git(&f.repo, &["version"]);
    assert_eq!(
        value["git_version"],
        git_version.strip_prefix("git version ").unwrap()
    );
    let route = entry(&value, "new", "route");
    assert_eq!(route["status"], "attributed", "{route}");
    assert_eq!(route["anchor"]["anchor_scope"], "definition");
    assert_eq!(route["commits"].as_array().unwrap().len(), 2);
    assert_eq!(route["commits"][0]["oid"], f.first);
    assert_eq!(route["commits"][0]["added"], 2);
    assert_eq!(route["commits"][0]["removed"], 1);
    assert_eq!(route["commits"][1]["oid"], f.second);
    assert_eq!(route["commits"][1]["methods"], json!(["line_history"]));
    let retired = entry(&value, "old", "retired");
    assert_eq!(retired["commits"][0]["oid"], f.deletion, "{retired}");
    assert_eq!(retired["commits"][0]["added"], 0);
    assert_eq!(retired["commits"][0]["removed"], 3);
    assert_eq!(
        retired["commits"][0]["methods"],
        json!(["reverse_blame_deletion"])
    );
    let added = entry(&value, "new", "added");
    assert_eq!(added["anchor"]["anchor_scope"], "whole_file");
    assert_eq!(added["commits"][0]["oid"], f.first);
    assert_eq!(added["commits"][0]["file_scope"], "whole_file");
}

#[test]
fn different_hunk_grouping_cannot_prove_an_edit() {
    let f = Fixture::new();
    let before = "        z\nfn b() {\n\n    y();\n#[test]\n\n";
    let after = "        z\nfn b() {\n\nfn b() {\n\n    y();\n#[test]\n    y();\n#[test]\n\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Before adjacent insertions");
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Insert two line groups near the original group");
    reference_comparison(
        &f,
        [before, after],
        [[1, 4], [3, 6]],
        [
            &[],
            &[reference(
                "added",
                &json!([[PATH, 3, 3, 3, 4], [PATH, 5, 4, 5, 5], [PATH, 6, 2, 6, 6]]),
            )],
        ],
        &[
            json!({"change":"added","from":{"old":"route","new":"route"},"to":{"new":"added"},"endpoint":"to","rel":"ref","roles":["read"]}),
        ],
    );
    let output = f
        .command_between(&old, &new, &f.repo)
        .arg("--reference-sites")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let sites = value["reference_sites"]["items"].as_array().unwrap();
    assert_eq!(sites.len(), 3);
    for site in sites {
        assert_eq!(site["reason"], "line_mapping_ambiguous", "{site}");
        assert_eq!(site["commits"], json!([]));
    }
    assert_eq!(
        entry(&value, "new", "route")["reason"],
        "line_mapping_ambiguous"
    );
    git(&f.repo, &["config", "diff.algorithm", "patience"]);
    git(&f.repo, &["config", "diff.indentHeuristic", "false"]);
    let configured = f
        .command_between(&old, &new, &f.repo)
        .arg("--reference-sites")
        .output()
        .unwrap();
    assert!(
        configured.status.success(),
        "{}",
        String::from_utf8_lossy(&configured.stderr)
    );
    assert_eq!(configured.stdout, output.stdout);
}

#[test]
fn indented_myers_can_disagree_on_the_corresponding_line() {
    let f = Fixture::new();
    let before =
        "    y();\n\t}\n}\n#[test]\n}\n        z\n// c\n#[test]\nfn b() {\n// c\n        z\n\n";
    let after = "    y();\n\t}\n}\n        z\n        z\n// c\n#[test]\nfn b() {\n// c\n        z\n\n\t}\n    y();\n// c\n\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Before shifting a repeated group");
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Edit a repeated group");
    reference_comparison(
        &f,
        [before, after],
        [[6, 5], [3, 3]],
        [
            &[],
            &[reference(
                "added",
                &json!([[PATH, 2, 0, 2, 1], [PATH, 3, 8, 3, 9]]),
            )],
        ],
        &[],
    );
    let output = f
        .command_between(&old, &new, &f.repo)
        .arg("--reference-sites")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let attachment: Value = serde_json::from_slice(&output.stdout).unwrap();
    let items = attachment["reference_sites"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{items:?}");
    for site in items {
        assert_eq!(site["reason"], "line_mapping_ambiguous", "{site}");
        assert_eq!(site["commits"], json!([]));
    }
}

#[test]
fn a_new_definition_keeps_certain_edits_in_a_shifted_insertion() {
    let f = Fixture::new();
    let before = "use sample::*;\n\n#[test]\nfn existing() {}\n";
    let inserted = "use sample::*;\n\n#[test]\nfn inserted() {\n    stable();\n}\n\n#[test]\nfn existing() {}\n";
    let after = inserted.replace("stable()", "revised()");
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Start with one test");
    fs::write(f.repo.join(PATH), inserted).unwrap();
    let addition = commit(&f.repo, "Insert a test with the same attribute");
    fs::write(f.repo.join(PATH), &after).unwrap();
    let revision = commit(&f.repo, "Revise the added test");
    reference_comparison(&f, [before, &after], [[3, 3], [3, 5]], [&[], &[]], &[]);

    // The alignments can move the test attribute between the insertion and
    // existing code. The lines from the function name through its brace agree.
    let (_, attachment) = f.run_between(&old, &revision);
    let row = entry(&attachment, "new", "route");
    assert_eq!(row["status"], "attributed", "{row}");
    let commits = row["commits"].as_array().unwrap();
    assert_eq!(commits.len(), 2, "{row}");
    assert_eq!(commits[0]["oid"], addition);
    assert_eq!(commits[0]["added"], 3);
    assert_eq!(commits[0]["removed"], 0);
    assert_eq!(commits[1]["oid"], revision);
    assert_eq!(commits[1]["added"], 1);
    assert_eq!(commits[1]["removed"], 1);
}

#[test]
fn a_new_definition_needs_stable_edit_group_counts() {
    let f = Fixture::new();
    let before = "}\n        zz();\n#[test]\n        z\n";
    let after = "#[test]\nfn b() {\n#[test]\n        z\n// comment\n        z\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Before changing a repeated group");
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Add a definition next to a disputed removal");
    reference_comparison(&f, [before, after], [[1, 1], [1, 1]], [&[], &[]], &[]);
    let (_, attachment) = f.run_between(&old, &new);
    let definition = entry(&attachment, "new", "route");
    assert_eq!(
        definition["reason"], "line_mapping_ambiguous",
        "{definition}"
    );
    assert_eq!(definition["commits"], json!([]));
}

#[test]
fn repeated_attribute_at_an_insertion_boundary_has_no_commit() {
    let f = Fixture::new();
    let before = SINGLE_TEST;
    let after = DOUBLED_TEST;
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Old test");
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Insert a test before the old test");
    reference_comparison(
        &f,
        [before, after],
        [[3, 3], [5, 5]],
        [
            &[reference("retired", &json!([[PATH, 2, 2, 2, 6]]))],
            &[reference("added", &json!([[PATH, 5, 2, 5, 6]]))],
        ],
        &[
            json!({"change":"added","from":{"old":"route","new":"route"},"to":{"new":"added"},"endpoint":"to","rel":"ref","roles":["read"]}),
        ],
    );

    let output = f
        .command_between(&old, &new, &f.repo)
        .arg("--reference-sites")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let sites = value["reference_sites"]["items"].as_array().unwrap();
    let new_site = sites.iter().find(|site| site["side"] == "new").unwrap();
    assert_eq!(new_site["reason"], "line_mapping_ambiguous", "{new_site}");
    assert_eq!(new_site["commits"], json!([]));

    let definition = value["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["side"] == "new" && row["entity_key"] == "route")
        .unwrap();
    assert_eq!(
        definition["reason"], "line_mapping_ambiguous",
        "{definition}"
    );
    assert_eq!(definition["commits"], json!([]));

    // The first occurrence maps without an edit in the range trace.
    reference_comparison(&f, [before, after], [[3, 3], [2, 2]], [&[], &[]], &[]);
    let (_, empty_trace) = f.run_between(&old, &new);
    let definition = entry(&empty_trace, "new", "route");
    assert_eq!(
        definition["reason"], "line_mapping_ambiguous",
        "{definition}"
    );
}

#[test]
fn renamed_attribute_does_not_hide_an_ambiguous_intermediate_mapping() {
    let f = Fixture::new();
    let before = SINGLE_TEST.replace("#[test]", "#[former]");
    fs::write(f.repo.join(PATH), &before).unwrap();
    let old = commit(&f.repo, "Begin with another attribute");
    fs::write(f.repo.join(PATH), SINGLE_TEST).unwrap();
    let first = commit(&f.repo, "Introduce the test attribute");
    fs::write(f.repo.join(PATH), DOUBLED_TEST).unwrap();
    let middle = commit(&f.repo, "Insert another test with the same attribute");
    let after = DOUBLED_TEST.replace(
        "#[test] // a test\nfn retired",
        "#[different] // a test\nfn retired",
    );
    fs::write(f.repo.join(PATH), &after).unwrap();
    let new = commit(&f.repo, "Rename the second attribute");
    reference_comparison(
        &f,
        [&before, &after],
        [[3, 3], [0, 0]],
        [&[], &[reference("added", &json!([[PATH, 2, 2, 2, 6]]))]],
        &[],
    );
    let output = f
        .command_between(&old, &new, &f.repo)
        .arg("--reference-sites")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let site = &value["reference_sites"]["items"][0];
    assert_eq!(site["reason"], "line_mapping_ambiguous", "{site}");
    assert_eq!(site["commits"], json!([]));

    // The other ending maps the retained attribute cleanly at the endpoints.
    // The range trace nevertheless counts its insertion in the middle commit.
    git(&f.repo, &["switch", "--detach", &middle]);
    let after = DOUBLED_TEST.replace(
        "#[test] // a test\nfn inserted",
        "#[different] // a test\nfn inserted",
    );
    fs::write(f.repo.join(PATH), &after).unwrap();
    let new = commit(&f.repo, "Rename the first attribute");
    reference_comparison(&f, [SINGLE_TEST, &after], [[3, 3], [5, 5]], [&[], &[]], &[]);
    let (_, value) = f.run_between(&first, &new);
    let definition = entry(&value, "new", "route");
    assert_eq!(
        definition["reason"], "line_mapping_ambiguous",
        "{definition}"
    );
    assert_eq!(definition["commits"], json!([]));
}

#[test]
fn old_definition_cannot_cross_an_ambiguous_intermediate_commit() {
    let f = Fixture::new();
    let before = "// comment\nfn b() {\n// comment\n    y();\n";
    let middle = "    if q {\n// comment\n    y();\n    y();\n";
    let after = "    if q {\n        zz();\n    y();\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Before replacing one comment");
    fs::write(f.repo.join(PATH), middle).unwrap();
    commit(&f.repo, "Replace one of two identical comments");
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Replace the other comment");
    reference_comparison(&f, [before, after], [[0, 0], [0, 0]], [&[], &[]], &[]);
    let (_, attachment) = f.run_between(&old, &new);
    let row = entry(&attachment, "old", "retired");
    assert_eq!(row["reason"], "line_mapping_ambiguous", "{row}");
    assert_eq!(row["commits"], json!([]));
}

#[test]
fn old_definition_requires_certain_mapping_between_endpoints() {
    let f = Fixture::new();
    let before = "    other_33();\n}\n    other_33();\n";
    let middle = "    other_33();\n}\n";
    let after = "}\n#[test_33]\n    stmt_33();\nfn_33 item_33() {\n    other_33();\n}\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Start with two identical calls");
    fs::write(f.repo.join(PATH), middle).unwrap();
    commit(&f.repo, "Delete the second call");
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Insert lines around the surviving call");
    reference_comparison(&f, [before, after], [[0, 0], [1, 4]], [&[], &[]], &[]);

    // Each first-parent step preserves the first call. The endpoint patch can
    // instead match the surviving call to the deleted occurrence.
    let (_, attachment) = f.run_between(&old, &new);
    let row = entry(&attachment, "old", "retired");
    assert_eq!(row["reason"], "line_mapping_ambiguous", "{row}");
    assert_eq!(row["commits"], json!([]));
}

#[test]
fn new_definition_follows_replaced_parent_lines() {
    let f = Fixture::new();
    let before = "\n// comment\n    if q {\n        z\n        zz();\nfn b() {\n    y();\n";
    let first = "\n// comment\n#[test]\n        z\n}\n        zz();\n#[test]\n    if q {\n";
    let second = "\n// comment\n}\n}\n\n// comment\n#[test]\n        z\n}\n        zz();\n#[test]\n    if q {\n";
    let after = "    if q {\n    if q {\n}\n}\n}\n\n        z\n// comment\n#[test]\n        z\n}\n        zz();\n#[test]\n    if q {\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Before adding a repeated comment");
    fs::write(f.repo.join(PATH), first).unwrap();
    commit(&f.repo, "Replace the first group");
    fs::write(f.repo.join(PATH), second).unwrap();
    commit(
        &f.repo,
        "Add a second group beginning with the same comment",
    );
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Replace the parent lines of the definition");
    reference_comparison(&f, [before, after], [[4, 5], [1, 1]], [&[], &[]], &[]);

    let (_, attachment) = f.run_between(&old, &new);
    let definition = entry(&attachment, "new", "route");
    assert_eq!(
        definition["reason"], "line_mapping_ambiguous",
        "{definition}"
    );
    assert_eq!(definition["commits"], json!([]));
}

#[test]
fn a_removal_next_to_a_repeated_attribute_is_ambiguous_on_the_old_side() {
    let f = Fixture::new();
    fs::write(f.repo.join(PATH), DOUBLED_TEST).unwrap();
    let old = commit(&f.repo, "Two tests share an attribute");
    fs::write(f.repo.join(PATH), SINGLE_TEST).unwrap();
    let new = commit(&f.repo, "Remove one of the tests");
    reference_comparison(
        &f,
        [DOUBLED_TEST, SINGLE_TEST],
        [[5, 6], [0, 0]],
        [&[], &[]],
        &[],
    );
    let (_, value) = f.run_between(&old, &new);
    let definition = entry(&value, "old", "retired");
    assert_eq!(
        definition["reason"], "line_mapping_ambiguous",
        "{definition}"
    );
    assert_eq!(definition["commits"], json!([]));
}

#[test]
fn reverse_blame_claim_requires_the_first_parent_patch() {
    let f = Fixture::new();
    let before = "\n    retired();\n";
    let after = "    retired();\n\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Blank line before the call");
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Move the blank line after the call");

    let range = format!("{old}..{new}");
    let blame = git(
        &f.repo,
        &[
            "blame",
            "--reverse",
            "--first-parent",
            "--line-porcelain",
            "-L",
            "2,2",
            &range,
            "--",
            PATH,
        ],
    );
    assert!(blame.contains(&format!("previous {new} {PATH}")), "{blame}");
    let patch = git(
        &f.repo,
        &[
            "diff",
            "--no-indent-heuristic",
            "--unified=0",
            &old,
            &new,
            "--",
            PATH,
        ],
    );
    assert!(patch.lines().any(|line| line == "@@ -1 +0,0 @@"), "{patch}");

    let mut prefix = entity("route", PATH, 0, 0);
    prefix["def"]["name"] = json!([0, 0, 0, 0]);
    prefix["def"]["body"] = json!([0, 0, 1, 0]);
    snapshot(
        &f.temp.path().join("old"),
        &[(PATH, before)],
        &[entity("retired", PATH, 1, 1), prefix],
    );
    snapshot(
        &f.temp.path().join("new"),
        &[(ADDED_PATH, ADDED), (PATH, after)],
        &[
            entity("added", ADDED_PATH, 0, 0),
            entity("route", PATH, 0, 0),
        ],
    );

    let output = f.command_between(&old, &new, &f.repo).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let retired = entry(&value, "old", "retired");
    assert_eq!(retired["reason"], "line_mapping_ambiguous", "{retired}");
    assert_eq!(retired["commits"], json!([]));
    let prefix = entry(&value, "old", "route");
    assert_eq!(prefix["anchor"]["anchor_scope"], "definition", "{prefix}");
}

#[test]
fn change_outside_new_anchor_stays_file_only() {
    let f = Fixture::new();
    let previous = git(&f.repo, &["rev-parse", "HEAD^"]);
    let output = f
        .command_between(&previous, &f.new, &f.repo)
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let route = entry(&value, "new", "route");
    assert_eq!(route["reason"], "no_line_changes", "{route}");
    assert_eq!(route["commits"], json!([]));
    let touched = &value["interval_commits"]["items"][0];
    assert_eq!(touched["oid"], f.new);
    assert_eq!(touched["paths"][0]["new_path"], PATH);
}

#[test]
fn hunkless_endpoint_merge_requires_agreement_on_hunk_bounds() {
    let prefix = "fn example() {\n// boundary\n    repeat();\n}\n";
    let suffix = "// boundary\n    repeat();\n}\n\n    finish();\n}\n";
    let before =
        format!("{prefix}\n    repeat();\n    repeat();\n    repeat();\n    repeat();\n{suffix}");
    let next = before.replacen("\n\n    repeat();", "\n\n\n    repeat();", 1);
    let middle =
        format!("{prefix}    other();\n\n\n    repeat();\n    repeat();\n    repeat();\n{suffix}");
    let after = format!(
        "{prefix}    other();\n    keep();\n\n    keep();\n\n\n    marker();\n    repeat();\n    repeat();\n{suffix}"
    );

    for crlf in [false, true] {
        let f = Fixture::new();
        let encode = |text: &str| {
            if crlf {
                text.trim_end_matches('\n').replace('\n', "\r\n")
            } else {
                text.to_owned()
            }
        };
        let make_commit = |text: &str, subject: &str, parents: &[&str]| {
            fs::write(f.repo.join(PATH), encode(text)).unwrap();
            git(&f.repo, &["add", "--", PATH]);
            let tree = git(&f.repo, &["write-tree"]);
            let mut args = vec!["commit-tree", &tree, "-m", subject];
            for parent in parents {
                args.extend(["-p", parent]);
            }
            git(&f.repo, &args)
        };
        let old = make_commit(&before, "Start with repeated calls", &[&f.new]);
        let first = make_commit(&next, "Add a blank line", &[&old]);
        let branch = make_commit(&format!("{before}// Side change\n"), "Side change", &[&old]);
        let merge = make_commit(&middle, "Merge with another call", &[&first, &branch]);
        let branch = make_commit(&format!("{next}// Side change\n"), "Side change", &[&first]);
        let new = make_commit(&after, "Merge the repeated insertion", &[&merge, &branch]);
        reference_comparison(
            &f,
            [&encode(&before), &encode(&after)],
            [[2, 2], [7, 7]],
            [&[], &[]],
            &[],
        );

        // The range log supplies no hunk. Myers puts only line 8 in its hunk,
        // while Histogram groups it with the two preceding lines.
        let (_, attachment) = f.run_between(&old, &new);
        let row = entry(&attachment, "new", "route");
        assert_eq!(row["reason"], "line_mapping_ambiguous", "{row}");
        assert_eq!(row["commits"], json!([]));
    }
}

#[test]
fn broad_file_scope_is_independent_of_line_counts() {
    let f = Fixture::new();
    let body = "// Revised\n\nfn route() -> u8 {\n    let count = 5;\n    count\n}\n\nfn rewritten() -> u8 {\n    // Separate change.\n    let rare = 100;\n    rare - 1\n}\n";
    fs::write(f.repo.join(PATH), body).unwrap();
    let wide = commit(&f.repo, "Rewrite the file");
    update_route_snapshot(&f, PATH, body);
    let (_, value) = f.run(&wide);
    let case = entry(&value, "new", "route");
    let evidence = case["commits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|commit| commit["oid"] == wide)
        .unwrap();
    assert_eq!(evidence["file_scope"], "broad");
    assert_eq!(evidence["added"], 2);
    assert_eq!(evidence["removed"], 2);
}

#[test]
fn several_definition_anchors_never_choose_one_for_the_group() {
    let f = Fixture::new();
    let root = f.temp.path().join("new");
    let mut rows = vec![
        entity("added", ADDED_PATH, 0, 0),
        json!({"key":"route","name":"route","symbol":"fixture route","group":true,"src":"scip:fixture"}),
        entity("route#one", PATH, 2, 5),
        entity("route#two", PATH, 7, 8),
    ];
    for row in &mut rows[2..] {
        row["member_of"] = json!("route");
        row["symbol"] = json!("fixture route");
    }
    write_rows(&root.join("entities.jsonl"), &rows);
    for (file, side) in [
        (root.join("manifest.json"), false),
        (f.temp.path().join("diff/manifest.json"), true),
    ] {
        let mut manifest: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        let counts = if side {
            &mut manifest["new"]["counts"]
        } else {
            &mut manifest["counts"]
        };
        counts["entities"] = json!(rows.len());
        fs::write(file, serde_json::to_vec(&manifest).unwrap()).unwrap();
    }
    let diff = f.temp.path().join("diff");
    let rows_path = diff.join("entities.jsonl");
    let mut changes: Vec<Value> = fs::read_to_string(&rows_path)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    changes.extend(rows[2..].iter().map(|row| {
        json!({
            "change":"added","new":row["key"],"name":row["name"],"file":PATH
        })
    }));
    write_rows(&rows_path, &changes);
    let manifest_path = diff.join("manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["counts"]["entities"]["added"] = json!(3);
    fs::write(manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    let (_, value) = f.run(&f.new);
    let group = entry(&value, "new", "route");
    assert_eq!(group["status"], "ambiguous", "{group}");
    assert_eq!(group["reason"], "multiple_definitions");
    assert_eq!(group["anchor"], Value::Null);
    assert_eq!(group["commits"], json!([]));
}
