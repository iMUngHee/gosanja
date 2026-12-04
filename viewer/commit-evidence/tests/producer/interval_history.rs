use std::fs;

use serde_json::{Value, json};

use crate::fixture::{
    Fixture, PATH, ROUTE, commit, entry, git, reference, reference_comparison,
    update_route_snapshot,
};

#[test]
fn interval_commits_and_limits() {
    let f = Fixture::new();
    let (_, value) = f.run(&f.new);
    assert_eq!(value["interval_commits"]["coverage"], "complete");
    let commits = value["interval_commits"]["items"].as_array().unwrap();
    assert_eq!(commits.len(), 5);
    assert_eq!(commits[0]["oid"], f.new);
    assert_eq!(commits[1]["oid"], f.outside);
    let paths = commits[1]["paths"].as_array().unwrap();
    assert!(paths.contains(&json!({"old_path":"notes/old name.txt","new_path":"notes/new name.txt","added":0,"removed":0,"binary":false})));
    assert!(paths.contains(&json!({"old_path":"notes/blob.bin","new_path":"notes/blob.bin","added":null,"removed":null,"binary":true})));
    assert!(paths.contains(
        &json!({"old_path":null,"new_path":"notes/empty.txt","added":0,"removed":0,"binary":false})
    ));
    assert!(commits[2]["paths"].as_array().unwrap().contains(&json!({
        "old_path":"notes/removed-empty.txt","new_path":null,"added":0,"removed":0,"binary":false
    })));
}

#[test]
fn uncertain_histories_are_scoped() {
    let f = Fixture::new();
    let renamed = "src/route map é.rs";
    git(&f.repo, &["mv", PATH, renamed]);
    let rename = commit(&f.repo, "Rename the route");
    let text = fs::read_to_string(f.repo.join(renamed)).unwrap();
    update_route_snapshot(&f, renamed, &text);
    let (_, value) = f.run(&rename);
    let case = entry(&value, "new", "route");
    assert_eq!(case["status"], "ambiguous", "{case}");
    assert_eq!(case["reason"], "line_mapping_ambiguous");
    assert_eq!(case["commits"], json!([]));
    assert_eq!(
        value["interval_commits"]["items"][0]["paths"][0]["new_path"],
        renamed
    );

    git(&f.repo, &["switch", "--orphan", "disconnected"]);
    fs::write(f.repo.join("unrelated"), "A separate history\n").unwrap();
    let separate = commit(&f.repo, "Start elsewhere");
    let (_, value) = f.run(&separate);
    assert_eq!(value["history"], "unsupported-interval");
    assert_eq!(
        value["interval_commits"],
        json!({
            "coverage":"unavailable","reasons":["unsupported_interval"],"items":[]
        })
    );
    assert_eq!(
        entry(&value, "new", "route")["reason"],
        "unsupported_history"
    );
}

#[test]
fn merge_uses_the_verified_first_parent() {
    let f = Fixture::new();
    git(&f.repo, &["switch", "-qc", "feature"]);
    let text = fs::read_to_string(f.repo.join(PATH))
        .unwrap()
        .replace("let n = 3", "let n = 4");
    fs::write(f.repo.join(PATH), &text).unwrap();
    let feature = commit(&f.repo, "Change feature line");
    git(&f.repo, &["switch", "-q", "main"]);
    git(
        &f.repo,
        &[
            "merge",
            "-q",
            "--no-ff",
            "-m",
            "Integrate feature",
            "feature",
        ],
    );
    let merged = git(&f.repo, &["rev-parse", "HEAD"]);
    update_route_snapshot(&f, PATH, &text);
    let (_, value) = f.run(&merged);
    let case = entry(&value, "new", "route");
    assert_eq!(case["status"], "attributed", "{case}");
    let lines = case["commits"].as_array().unwrap();
    assert!(
        lines.iter().any(|commit| commit["oid"] == merged
            && commit["added"] == 1
            && commit["removed"] == 1),
        "{case}"
    );
    assert!(lines.iter().all(|commit| commit["oid"] != feature));
    assert_eq!(
        value["interval_commits"]["items"][0]["paths"][0]["added"],
        1
    );
    assert_eq!(
        value["interval_commits"]["items"][0]["paths"][0]["removed"],
        1
    );

    fs::write(f.repo.join("notes/after-merge.txt"), "Release notes\n").unwrap();
    let later = commit(&f.repo, "Publish release notes");
    let (_, after) = f.run(&later);
    let case = entry(&after, "new", "route");
    assert_eq!(case["reason"], "line_mapping_ambiguous", "{case}");
    assert_eq!(case["commits"], json!([]));
}

#[test]
fn large_change_keeps_a_sorted_path_prefix() {
    let f = Fixture::new();
    for index in 0..16_386 {
        fs::write(f.repo.join(format!("notes/case-{index:05}")), []).unwrap();
    }
    let oid = commit(&f.repo, "Update many files");
    let after = fs::read_to_string(f.repo.join(PATH)).unwrap();
    let refs = [reference("route", &json!([[PATH, 3, 4, 3, 5]]))];
    reference_comparison(&f, [ROUTE, &after], [[6, 4], [2, 5]], [&refs, &refs], &[]);
    let output = f.command(&oid).arg("--reference-sites").output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let facts = &value["interval_commits"];
    assert_eq!(facts["coverage"], "truncated");
    assert!(
        facts["reasons"]
            .as_array()
            .unwrap()
            .contains(&json!("path_limit"))
    );
    assert_eq!(facts["items"][0]["path_coverage"], "truncated");
    let paths = facts["items"][0]["paths"].as_array().unwrap();
    assert_eq!(paths.len(), 16_384);
    assert_eq!(paths[0]["new_path"], "notes/case-00000");
    assert_eq!(paths[16_383]["new_path"], "notes/case-16383");
    assert_eq!(entry(&value, "new", "route")["commits"][0]["oid"], f.first);
    let sites = &value["reference_sites"];
    assert_eq!(sites["coverage"], "unavailable");
    assert_eq!(sites["reasons"]["path_coverage_incomplete"], 2);
    assert_eq!(sites["items"], json!([]));
    assert_eq!(sites["git_calls"], 0);
}
