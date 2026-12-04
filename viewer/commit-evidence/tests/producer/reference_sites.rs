use std::{fs, path::PathBuf, process::Command};

use serde_json::{Value, json};

#[cfg(unix)]
use crate::fixture::GitShim;
use crate::fixture::{
    ADDED, ADDED_PATH, DOUBLED_TEST, Fixture, PATH, SINGLE_TEST, commit, entry, git, reference,
    reference_comparison,
};

#[test]
fn reference_sites_extension_proves_only_changed_reference_lines() {
    let f = Fixture::new();
    let before = "fn route() {\n    retired();\n    route();\n}\nfn retired() {}\n";
    let replacement = "fn route() {\n    added();\n    route();\n}\n";
    let after = format!("// Shift the lines.\n{replacement}");
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Use the old target");
    fs::write(f.repo.join(PATH), replacement).unwrap();
    let change = commit(&f.repo, "Replace the reference");
    fs::write(f.repo.join(PATH), &after).unwrap();
    let new = commit(&f.repo, "Shift the references without changing them");
    reference_comparison(
        &f,
        [before, &after],
        [[4, 3], [1, 4]],
        [
            &[
                reference("retired", &json!([[PATH, 1, 4, 1, 11]])),
                reference("route", &json!([[PATH, 1, 4, 2, 9], [PATH, 2, 4, 2, 9]])),
            ],
            &[
                reference("added", &json!([[PATH, 2, 4, 2, 9]])),
                reference("route", &json!([[PATH, 2, 4, 3, 9], [PATH, 3, 4, 3, 9]])),
            ],
        ],
        &[
            json!({"change":"removed","from":{"old":"route","new":"route"},"to":{"old":"retired"},"endpoint":"to","rel":"ref","roles":["read"]}),
            json!({"change":"added","from":{"old":"route","new":"route"},"to":{"new":"added"},"endpoint":"to","rel":"ref","roles":["read"]}),
        ],
    );

    let command = || f.command_between(&old, &new, &f.repo);
    let legacy = command().output().unwrap();
    assert!(
        legacy.status.success(),
        "{}",
        String::from_utf8_lossy(&legacy.stderr)
    );
    let output = command().arg("--reference-sites").output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["version"], "1.1");
    value["version"] = json!("1.0");
    let section = value
        .as_object_mut()
        .unwrap()
        .remove("reference_sites")
        .unwrap();
    assert_eq!(
        value,
        serde_json::from_slice::<Value>(&legacy.stdout).unwrap()
    );
    assert_eq!(section["reasons"]["unsupported_range"], 2);
    let sites = section["items"].as_array().unwrap();
    assert_eq!(sites.len(), 2, "{section}");
    for (site, side, to, range, method, added, removed) in [
        (
            &sites[0],
            "old",
            "retired",
            [1, 4, 1, 11],
            "reverse_blame_deletion",
            0,
            1,
        ),
        (
            &sites[1],
            "new",
            "added",
            [2, 4, 2, 9],
            "line_history",
            1,
            0,
        ),
    ] {
        assert_eq!(site["side"], side);
        assert_eq!(site["from"], "route");
        assert_eq!(site["to"], to);
        assert_eq!(site["roles"], json!(["read"]));
        assert_eq!(site["path"], PATH);
        assert_eq!(site["range"], json!(range));
        assert_eq!(site["status"], "attributed", "{site}");
        assert_eq!(site["commits"][0]["oid"], change);
        assert_eq!(site["commits"][0]["methods"], json!([method]));
        assert_eq!(site["commits"][0]["added"], added);
        assert_eq!(site["commits"][0]["removed"], removed);
    }
}

#[test]
fn omission_index_uses_original_site_order_on_each_side() {
    let f = Fixture::new();
    let before = "fn route() {\n    retired();\n    route();\n}\nfn retired() {}\n";
    let after = "fn route() {\n    added();\n    route();\n}\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Use the old target");
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Replace the reference");
    let mut first_new_row = reference(
        "route",
        &json!([
            [PATH, 2, 0, 2, 0],
            [PATH, 2, 0, 2, 1],
            [PATH, 2, 1, 2, 2],
            [PATH, 2, 2, 2, 3],
            [PATH, 2, 3, 2, 4],
            [PATH, 2, 4, 2, 9],
            [PATH, 2, 5, 2, 6],
            [PATH, 2, 6, 3, 0],
        ]),
    );
    first_new_row["roles"] = json!(["write", "read"]);
    reference_comparison(
        &f,
        [before, after],
        [[4, 3], [0, 3]],
        [
            &[reference(
                "retired",
                &json!([[PATH, 1, 4, 1, 11], [PATH, 2, 4, 2, 4]]),
            )],
            &[
                first_new_row,
                json!({"from":"route","rel":"implements","to":"added","sites":[[PATH,1,4,1,9]],"src":"fixture"}),
                reference(
                    "added",
                    &json!([
                        [PATH, 1, 0, 1, 0],
                        [PATH, 1, 4, 1, 9],
                        [PATH, u32::MAX, 0, u32::MAX, 1],
                    ]),
                ),
            ],
        ],
        &[],
    );

    let attachment = |revision: &str, flag: &str| {
        let output = f
            .command_between(&old, revision, &f.repo)
            .arg(flag)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let mut value = attachment(&new, "--reference-site-counts");
    assert_eq!(value["version"], "1.2");
    let section = &mut value["reference_sites"];
    assert_eq!(
        section.as_object_mut().unwrap().remove("omission_index"),
        Some(json!({
            "old": {"recorded": 2, "omitted_bits": "02"},
            "new": {"recorded": 11, "omitted_bits": "8105"}
        })),
    );
    assert_eq!(section["counts"]["omitted"], 5);
    assert_eq!(section["reasons"]["range_invalid"], 1);
    assert_eq!(section["counts"]["unchanged"], 6);
    assert_eq!(section["counts"]["attributed"], 2);
    value["version"] = json!("1.1");
    assert_eq!(value, attachment(&new, "--reference-sites"));

    let tree = git(&f.repo, &["write-tree"]);
    let disconnected = git(&f.repo, &["commit-tree", &tree, "-m", "Unrelated history"]);
    let value = attachment(&disconnected, "--reference-site-counts");
    let section = &value["reference_sites"];
    assert_eq!(section["coverage"], "unavailable");
    assert_eq!(section["counts"]["omitted"], 13);
    assert_eq!(section["items"], json!([]));
    assert_eq!(
        section["omission_index"],
        json!({
            "old": {"recorded": 2, "omitted_bits": "03"},
            "new": {"recorded": 11, "omitted_bits": "ff07"}
        }),
    );
}

#[test]
fn legacy_reference_section_names_missing_history_even_without_sites() {
    let f = Fixture::new();
    let tree = git(&f.repo, &["write-tree"]);
    let disconnected = git(&f.repo, &["commit-tree", &tree, "-m", "Unrelated history"]);
    let output = f
        .command(&disconnected)
        .arg("--reference-sites")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let section = concat!(
        r#","reference_sites":{"coverage":"unavailable","counts":{"recorded":0,"unchanged":0,"attributed":0,"ambiguous":0,"unavailable":0,"omitted":0},"reasons":{"unsupported_history":0},"git_calls":0,"items":[]}}"#,
        "\n",
    );
    assert!(output.stdout.ends_with(section.as_bytes()));
}

#[test]
fn omission_index_reserves_cli_bytes_and_marks_later_file_groups() {
    let f = Fixture::new();
    let before = "fn route() {\n    retired();\n}\nfn retired() {}\n";
    let after = "fn route() {}\n";
    fs::remove_file(f.repo.join(ADDED_PATH)).unwrap();
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Before the added file");
    fs::write(f.repo.join(PATH), after).unwrap();
    fs::write(f.repo.join(ADDED_PATH), ADDED).unwrap();
    let new = commit(&f.repo, "Replace the old file reference");
    reference_comparison(
        &f,
        [before, after],
        [[3, 2], [0, 0]],
        [
            &[reference("retired", &json!([[PATH, 1, 4, 1, 11]]))],
            &[reference("added", &json!([[ADDED_PATH, 0, 3, 0, 8]]))],
        ],
        &[],
    );
    let command = f.command_between(&old, &new, &f.repo);
    let legacy = f
        .command_between(&old, &new, &f.repo)
        .arg("--reference-sites")
        .output()
        .unwrap();
    assert!(
        legacy.status.success(),
        "{}",
        String::from_utf8_lossy(&legacy.stderr)
    );
    let legacy: Value = serde_json::from_slice(&legacy.stdout).unwrap();
    let items = legacy["reference_sites"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["side"], "old");
    assert_eq!(items[0]["status"], "attributed");
    assert_eq!(items[1]["side"], "new");
    assert_eq!(items[1]["path"], ADDED_PATH);

    let build = Command::new(env!("CARGO"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "build",
            "--locked",
            "--example",
            "producer_with_reference_limit",
            "--message-format=json",
        ])
        .args((!cfg!(debug_assertions)).then_some("--release"))
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let executable = String::from_utf8(build.stdout)
        .unwrap()
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find_map(|row| row["executable"].as_str().map(PathBuf::from))
        .unwrap();
    let run = |limit: usize| {
        Command::new(&executable)
            .arg(limit.to_string())
            .args(command.get_args())
            .arg("--reference-site-counts")
            .output()
            .unwrap()
    };
    let empty_index = r#","omission_index":{"old":{"recorded":1,"omitted_bits":"00"},"new":{"recorded":1,"omitted_bits":"00"}}"#;
    let section_overhead = 1024 + empty_index.len();
    let error = run(section_overhead - 1);
    assert_eq!(error.status.code(), Some(1));
    assert_eq!(error.stdout, b"");
    assert!(
        String::from_utf8_lossy(&error.stderr).contains(
            "reference-site omission index exceeds the attachment byte allowance; use --reference-sites for 1.1"
        )
    );

    // After reserving the index, the Old item falls one byte short. The New
    // file group starts with the exhausted budget.
    let old_item_bytes = serde_json::to_vec(&items[0]).unwrap().len() + 1;
    let result = run(section_overhead + old_item_bytes - 1);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let value: Value = serde_json::from_slice(&result.stdout).unwrap();
    let section = &value["reference_sites"];
    assert_eq!(section["items"], json!([]));
    assert_eq!(section["reasons"]["byte_limit"], 2);
    assert_eq!(section["counts"]["omitted"], 2);
    assert_eq!(
        section["omission_index"],
        json!({
            "old": {"recorded": 1, "omitted_bits": "01"},
            "new": {"recorded": 1, "omitted_bits": "01"}
        }),
    );
}

#[test]
fn reference_sites_reject_surviving_tokens_and_moved_lines() {
    let f = Fixture::new();
    let before = "fn route() {\n    route(1);\n    moved();\n    a();\n    b();\n    c();\n}\nfn retired() {}\n";
    let after = "fn route() {\n    route(2);\n    a();\n    b();\n    c();\n    moved();\n    fresh();\n    shifted();\n}\n";
    let other_path = f.repo.join("notes/transferred.txt");
    fs::write(&other_path, "shifted();\n").unwrap();
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Reference before the edit");
    fs::write(f.repo.join(PATH), after).unwrap();
    fs::remove_file(other_path).unwrap();
    let new = commit(&f.repo, "Edit arguments, move a line and add a reference");
    reference_comparison(
        &f,
        [before, after],
        [[7, 6], [0, 8]],
        [
            &[reference(
                "route",
                &json!([[PATH, 1, 4, 1, 9], [PATH, 2, 4, 2, 9]]),
            )],
            &[reference(
                "route",
                &json!([
                    [PATH, 1, 4, 1, 9],
                    [PATH, 5, 4, 5, 9],
                    [PATH, 6, 4, 6, 9],
                    [PATH, 7, 4, 7, 11]
                ]),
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
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let section = &value["reference_sites"];
    assert_eq!(section["counts"]["ambiguous"], 5, "{section}");
    assert_eq!(section["reasons"]["unverified_movement"], 5);
    assert_eq!(section["counts"]["attributed"], 1);
    let fresh = &section["items"][4];
    assert_eq!(fresh["side"], "new");
    assert_eq!(fresh["range"], json!([6, 4, 6, 9]));
    assert_eq!(fresh["commits"][0]["oid"], new);
}

#[test]
fn reference_sites_do_not_attribute_tokens_retained_across_commits() {
    let f = Fixture::new();
    let before = "fn route() {\n    route(1);\n}\nfn retired() {}\n";
    let after = "fn route() {\n    route(2);\n}\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Establish reference");
    fs::write(f.repo.join(PATH), "fn route() {\n    temporary();\n}\n").unwrap();
    commit(&f.repo, "Remove the reference during a refactor");
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(
        &f.repo,
        "Restore the same reference with a different argument",
    );
    let rows = [reference("route", &json!([[PATH, 1, 4, 1, 9]]))];
    reference_comparison(&f, [before, after], [[3, 2], [0, 2]], [&rows, &rows], &[]);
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
    let section = &value["reference_sites"];
    assert_eq!(section["counts"]["attributed"], 0, "{section}");
    assert_eq!(section["reasons"]["unverified_movement"], 2, "{section}");
}

#[test]
fn reference_site_needs_a_range_trace_for_an_earlier_merge() {
    let f = Fixture::new();
    let before = "fn route() {\n    a();\n    b();\n}\nfn retired() {}\n";
    let after = "fn route() {\n    a();\n    fresh();\n    b();\n}\nfn retired() {}\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Before the reference");
    git(&f.repo, &["switch", "-qc", "reference-feature"]);
    fs::write(f.repo.join(PATH), after).unwrap();
    commit(&f.repo, "Introduce a reference on the feature branch");
    git(&f.repo, &["switch", "-q", "main"]);
    git(
        &f.repo,
        &[
            "merge",
            "-q",
            "--no-ff",
            "-m",
            "Integrate the reference",
            "reference-feature",
        ],
    );
    let merge = git(&f.repo, &["rev-parse", "HEAD"]);
    fs::write(f.repo.join("notes/release.txt"), "Later release notes\n").unwrap();
    let later = commit(&f.repo, "Publish release notes");
    reference_comparison(
        &f,
        [before, after],
        [[4, 3], [0, 4]],
        [&[], &[reference("route", &json!([[PATH, 2, 4, 2, 9]]))]],
        &[
            json!({"change":"added","from":{"old":"route","new":"route"},"to":{"old":"route","new":"route"},"rel":"ref","roles":["read"]}),
        ],
    );
    let run = |new| {
        let output = f
            .command_between(&old, new, &f.repo)
            .arg("--reference-sites")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["reference_sites"]["items"][0]
            .clone()
    };
    let endpoint = run(&merge);
    assert_eq!(endpoint["status"], "attributed", "{endpoint}");
    assert_eq!(endpoint["commits"][0]["oid"], merge);
    let earlier = run(&later);
    assert_eq!(earlier["reason"], "line_mapping_ambiguous", "{earlier}");
    assert_eq!(earlier["commits"], json!([]));
}

#[cfg(unix)]
#[test]
fn reverse_blame_cannot_claim_an_ambiguous_deletion_at_another_coordinate() {
    let f = Fixture::new();
    let end = "fn separate() {}\n#[test] // a test\n";
    let before = format!("{DOUBLED_TEST}{end}");
    let after = format!("{SINGLE_TEST}{end}");
    let anchor = u32::try_from(before.lines().count()).unwrap();
    fs::write(f.repo.join(PATH), &before).unwrap();
    let old = commit(&f.repo, "Before deleting one of the identical attributes");
    fs::write(f.repo.join(PATH), &after).unwrap();
    let new = commit(&f.repo, "Remove one test");
    reference_comparison(
        &f,
        [&before, &after],
        [[anchor - 1, 0], [0, 0]],
        [&[], &[]],
        &[],
    );
    let (_, unmodified) = f.run_between(&old, &new);
    assert_eq!(
        entry(&unmodified, "old", "retired")["reason"],
        "no_line_changes"
    );

    let shim = GitShim::new(&f);
    fs::write(
        shim.directory.join("blame-range"),
        format!("{anchor},{anchor}\n"),
    )
    .unwrap();
    fs::write(
        shim.directory.join("blame"),
        format!(
            "{old} 6 {anchor} 1\nprevious {new} {PATH}\nfilename {PATH}\n\t#[test] // a test\n"
        ),
    )
    .unwrap();
    let attachment = shim.run(&f, &old, &new);
    let definition = entry(&attachment, "old", "retired");
    assert_eq!(
        definition["reason"], "line_mapping_ambiguous",
        "{definition}"
    );
    assert_eq!(definition["commits"], json!([]));
}

#[cfg(unix)]
#[test]
fn reference_site_requires_the_exact_trace_rank_and_source_bytes() {
    let f = Fixture::new();
    let before = "fn route() {\n    former();\n    step(0);\n}\nfn retired() {}\n";
    let interim = "fn route() {\n    interim();\n    step(0);\n}\n";
    let after = "fn route() {\n    added();\n    step(1);\n}\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Before the site");
    fs::write(f.repo.join(PATH), interim).unwrap();
    let wrong = commit(&f.repo, "Another edit on the same line");
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Introduce the final site");
    reference_comparison(
        &f,
        [before, after],
        [[4, 3], [0, 3]],
        [&[], &[reference("added", &json!([[PATH, 1, 4, 1, 9]]))]],
        &[
            json!({"change":"added","from":{"old":"route","new":"route"},"to":{"new":"added"},"endpoint":"to","rel":"ref","roles":["read"]}),
        ],
    );

    let shim = GitShim::new(&f);
    let trace = shim.directory.join("trace");
    let check = || shim.run(&f, &old, &new)["reference_sites"]["items"][0].clone();
    assert_eq!(check()["commits"][0]["oid"], new);

    fs::write(&trace, []).unwrap();
    let empty = check();
    assert_eq!(empty["reason"], "line_mapping_ambiguous", "{empty}");
    assert_eq!(empty["commits"], json!([]));

    let patch = git(
        &f.repo,
        &[
            "diff",
            "--no-indent-heuristic",
            "--unified=0",
            &old,
            &wrong,
            "--",
            PATH,
        ],
    );
    fs::write(&trace, format!("\0{wrong}\0\n{patch}\n")).unwrap();
    let wrong_rank = check();
    assert_eq!(
        wrong_rank["reason"], "line_mapping_ambiguous",
        "{wrong_rank}"
    );
    assert_eq!(wrong_rank["commits"], json!([]));

    let adjacent_trace = git(
        &f.repo,
        &[
            "log",
            "--first-parent",
            "--format=%x00%H%x00",
            "-L",
            &format!("3,3:{PATH}"),
            &format!("{wrong}..{new}"),
        ],
    );
    fs::write(&trace, format!("{adjacent_trace}\n")).unwrap();
    let wrong_line = check();
    assert_eq!(
        wrong_line["reason"], "line_mapping_ambiguous",
        "{wrong_line}"
    );
    assert_eq!(wrong_line["commits"], json!([]));

    fs::remove_file(trace).unwrap();
    fs::write(shim.directory.join("rewrite-patch"), []).unwrap();
    let wrong_bytes = check();
    assert_eq!(
        wrong_bytes["reason"], "line_mapping_ambiguous",
        "{wrong_bytes}"
    );
    assert_eq!(wrong_bytes["commits"], json!([]));
}

#[cfg(unix)]
#[test]
fn reference_site_command_budget_reports_every_omission() {
    let f = Fixture::new();
    let before = "fn route() {\n}\nfn retired() {}\n";
    let after = format!("fn route() {{\n{}}}\n", "    added();\n".repeat(8_006));
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Before the references");
    fs::write(f.repo.join("unrelated.txt"), "Unrelated\n").unwrap();
    let unrelated = commit(&f.repo, "Change an unrelated file");
    fs::write(f.repo.join(PATH), &after).unwrap();
    let new = commit(&f.repo, "Add many individually traceable lines");
    let sites = (1..=8_006)
        .map(|line| json!([PATH, line, 4, line, 9]))
        .collect::<Vec<_>>();
    reference_comparison(
        &f,
        [before, &after],
        [[2, 1], [0, 8_007]],
        [&[], &[reference("added", &json!(sites))]],
        &[
            json!({"change":"added","from":{"old":"route","new":"route"},"to":{"new":"added"},"endpoint":"to","rel":"ref","roles":["read"]}),
        ],
    );
    let shim = GitShim::new(&f);
    fs::write(shim.directory.join("trace"), []).unwrap();
    let value = shim.run_with_flag(&f, &old, &new, "--reference-site-counts");
    let sites = &value["reference_sites"];
    assert_eq!(sites["git_calls"], 8_000);
    assert_eq!(sites["coverage"], "truncated");
    let skipped = sites["counts"]["omitted"].as_u64().unwrap();
    let skipped_sites = usize::try_from(skipped).unwrap();
    assert!(skipped > 0);
    assert_eq!(sites["reasons"]["trace_limit"], skipped);
    assert_eq!(
        sites["counts"]["ambiguous"].as_u64().unwrap() + skipped,
        8_006
    );
    let omitted = |section: &Value| {
        let bitmap = section["omission_index"]["new"]["omitted_bits"]
            .as_str()
            .unwrap();
        assert_eq!(bitmap.len(), 2 * 8_006usize.div_ceil(8));
        (0..bitmap.len() / 2)
            .flat_map(|byte| {
                let bits = u8::from_str_radix(&bitmap[2 * byte..2 * byte + 2], 16).unwrap();
                (0..8).filter_map(move |bit| ((bits & (1 << bit)) != 0).then_some(8 * byte + bit))
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        omitted(sites),
        ((8_006 - skipped_sites)..8_006).collect::<Vec<_>>()
    );

    let last = sites["items"].as_array().unwrap().last().unwrap()["range"][0]
        .as_u64()
        .unwrap()
        + 1;
    fs::write(
        shim.directory.join("late-trace"),
        format!("{last},{last}:{PATH}\n"),
    )
    .unwrap();
    fs::write(
        shim.directory.join("late-result"),
        format!("\0{unrelated}\0\n"),
    )
    .unwrap();
    let interrupted = shim.run_with_flag(&f, &old, &new, "--reference-site-counts");
    let interrupted = &interrupted["reference_sites"];
    assert_eq!(interrupted["git_calls"], 8_000);
    assert_eq!(interrupted["reasons"]["trace_limit"], skipped + 1);
    assert_eq!(interrupted["counts"]["omitted"], skipped + 1);
    assert_eq!(
        omitted(interrupted),
        ((8_005 - skipped_sites)..8_006).collect::<Vec<_>>(),
    );
    assert_eq!(
        interrupted["items"].as_array().unwrap().len() + 1,
        sites["items"].as_array().unwrap().len()
    );
}

#[test]
fn reference_site_entry_budget_keeps_each_relationships_first_site() {
    let f = Fixture::new();
    let before = "fn route() {\n}\nfn retired() {}\n";
    let after = format!(
        "fn route() {{\n    {}\n    fresh();\n}}\n",
        "added(); ".repeat(25_001)
    );
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Establish the definitions");
    fs::write(f.repo.join(PATH), &after).unwrap();
    let new = commit(&f.repo, "Add two reference relations");
    let sites = (0..25_001)
        .map(|index| json!([PATH, 1, 4 + index * 9, 1, 9 + index * 9]))
        .collect::<Vec<_>>();
    reference_comparison(
        &f,
        [before, &after],
        [[2, 1], [0, 3]],
        [
            &[],
            &[
                reference("added", &json!(sites)),
                reference("route", &json!([[PATH, 2, 4, 2, 9]])),
            ],
        ],
        &[
            json!({"change":"added","from":{"old":"route","new":"route"},"to":{"old":"route","new":"route"},"rel":"ref","roles":["read"]}),
            json!({"change":"added","from":{"old":"route","new":"route"},"to":{"new":"added"},"endpoint":"to","rel":"ref","roles":["read"]}),
        ],
    );
    let output = f
        .command_between(&old, &new, &f.repo)
        .arg("--reference-site-counts")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let sites = &value["reference_sites"];
    assert_eq!(sites["coverage"], "truncated");
    assert_eq!(sites["reasons"]["entry_limit"], 2);
    assert_eq!(sites["counts"]["attributed"], 25_000);
    assert_eq!(
        sites["omission_index"],
        json!({
            "old": {"recorded": 0, "omitted_bits": ""},
            "new": {"recorded": 25_002, "omitted_bits": format!("{}8001", "00".repeat(3124))}
        }),
    );
    let items = sites["items"].as_array().unwrap();
    assert_eq!(items.len(), 25_000);
    assert_eq!(items[0]["range"], json!([1, 4, 1, 9]));
    assert_eq!(items[24_999]["to"], "route");
    assert_eq!(items[24_999]["range"], json!([2, 4, 2, 9]));
}

#[test]
fn movement_checks_identifier_boundaries_and_known_language() {
    let f = Fixture::new();
    let before = "fn route() {\n    position_encoding();\n}\nfn retired() {}\n";
    let after = "fn route() {\n    position();\n}\n";
    let readme = f.repo.join("notes/position.md");
    fs::write(&readme, "The position in this example.\n").unwrap();
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(
        &f.repo,
        "Use a different identifier and mention the idea in prose",
    );
    fs::remove_file(readme).unwrap();
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Add the actual reference");
    reference_comparison(
        &f,
        [before, after],
        [[3, 2], [0, 2]],
        [&[], &[reference("added", &json!([[PATH, 1, 4, 1, 12]]))]],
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
    let site = &value["reference_sites"]["items"][0];
    assert_eq!(site["commits"][0]["oid"], new, "{site}");
}
