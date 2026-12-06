use serde_json::json;
use std::fs;

use super::support::{
    DIRECTIONS, FILES, WORKSPACE, check, check_report, key, read_rows, reference, snapshot,
    update_manifest, write_rows,
};

#[test]
fn workspace_report_separates_internal_and_unresolved_package_evidence() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), WORKSPACE).expect("workspace policy");
    let current = snapshot(
        root,
        "current",
        &[FILES[0], FILES[1], ("tests", "alpha/tests/use.rs")],
        vec![reference("alpha", "beta", "alpha/lib.rs", &[1, 2])],
        &[],
    );
    let external = |manager: &str, package: &str| {
        json!({"key":format!("{manager}:{package}:pending()."),
               "symbol":format!("fixture {manager} {package} 1.0.0 pending()."),
               "package":{"manager":manager,"name":package,"version":"1.0.0"},
               "src":"scip:fixture"})
    };
    write_rows(
        &current,
        "externals",
        &[external("cargo", "beta"), external("npm", "beta")],
    );
    let test_key = "cargo:alpha:tests().";
    let mut entities = read_rows(&current, "entities");
    let test_source = entities
        .iter_mut()
        .find(|row| row["name"] == "tests")
        .expect("test source");
    test_source["key"] = json!(test_key);
    test_source["symbol"] = json!("fixture cargo alpha 1.0.0 tests().");
    entities.sort_by(|a, b| a["key"].as_str().cmp(&b["key"].as_str()));
    write_rows(&current, "entities", &entities);
    let mut relations = read_rows(&current, "relations");
    for (manager, file) in [("cargo", "alpha/tests/use.rs"), ("npm", "alpha/lib.rs")] {
        let mut relation = reference("alpha", "beta", file, &[3, 4]);
        relation["to"] = json!(format!("{manager}:beta:pending()."));
        relations.push(relation);
    }
    let mut test_reference = reference("tests", "beta", "alpha/tests/use.rs", &[4, 5]);
    test_reference["from"] = json!(test_key);
    relations.push(test_reference);
    write_rows(&current, "relations", &relations);
    update_manifest(&current, |m| {
        m["counts"]["relations"] = json!(4);
        m["counts"]["externals"] = json!(2);
    });
    let report = check_report(root, &current, None, 0, Some("check-workspace.json"));
    let workspace = &report["rules"][0]["workspace"];
    assert_eq!(
        workspace["internal"],
        json!([
            {"from":"alpha","to":"beta","scope":"production","count":1,
             "site":{"file":"alpha/lib.rs","line":2},"forbidden":false},
            {"from":"alpha","to":"beta","scope":"test","count":1,
             "site":{"file":"alpha/tests/use.rs","line":5},"forbidden":false},
        ])
    );
    assert_eq!(
        workspace["unresolved-external"],
        json!([{"from":"alpha","to":"beta","scope":"test",
        "count":1,"site":{"file":"alpha/tests/use.rs","line":4},"forbidden":false}])
    );

    let direct = WORKSPACE.to_owned() + "\ntarget-placement = \"direct-definition\"\n";
    fs::write(root.join("gosanja.toml"), direct).expect("direct policy");
    let report = check(root, &current, None, 0);
    assert_eq!(
        report["rules"][0]["workspace"]["unresolved-external"],
        json!([])
    );

    let deny = WORKSPACE.replace(
        "allowed = [{ from = \"alpha\", to = \"beta\" }]",
        "allowed = []",
    );
    fs::write(root.join("gosanja.toml"), deny).expect("deny all");
    let report = check(root, &current, None, 1);
    assert_eq!(
        report["rules"][0]["workspace"]["unresolved-external"][0]["forbidden"],
        true
    );
    relations.retain(|row| row["to"] != key("beta"));
    write_rows(&current, "relations", &relations);
    update_manifest(&current, |m| {
        m["counts"]["relations"] = json!(2);
    });
    let report = check(root, &current, None, 0);
    assert_eq!(report["rules"][0]["workspace"]["internal"], json!([]));
    assert_eq!(
        report["rules"][0]["workspace"]["unresolved-external"][0]["forbidden"],
        true
    );
}

#[test]
fn workspace_report_locates_omitted_packages_and_held_observations() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), WORKSPACE).expect("workspace policy");
    let current = snapshot(
        root,
        "current",
        &[FILES[0], FILES[1], ("omitted", "alpha/nested/lib.rs")],
        vec![],
        &[json!({"gap":"source-unavailable","file":"beta/missing.rs","src":"scip:fixture"})],
    );
    let report = check_report(root, &current, None, 4, Some("check-workspace-held.json"));
    let workspace = &report["rules"][0]["workspace"];
    assert_eq!(
        workspace["undeclared-packages"],
        json!([{"manager":"cargo","name":"omitted",
        "site":{"file":"alpha/nested/lib.rs","line":1}}])
    );
    assert_eq!(
        workspace["holds"],
        json!([{"reason":"missing-observation",
        "path":"beta/missing.rs","record":{"file":"gaps.jsonl","line":1},
        "gap":"source-unavailable"}])
    );
}

#[test]
fn workspace_report_preserves_relations_without_sites_as_holds() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), WORKSPACE).expect("workspace policy");
    let current = snapshot(
        root,
        "current",
        &[FILES[0], FILES[1]],
        vec![reference("alpha", "beta", "alpha/lib.rs", &[])],
        &[],
    );
    let report = check(root, &current, None, 0);
    assert_eq!(report["rules"][0]["directions"]["declared"][0]["count"], 0);
    assert_eq!(
        report["rules"][0]["directions"]["declared"][0]["evidence-held"],
        true
    );
    assert_eq!(
        report["rules"][0]["workspace"]["holds"],
        json!([{
            "reason":"reference-site-unavailable",
            "record":{"file":"relations.jsonl","line":1}
        }])
    );
}

#[test]
fn workspace_placement_uses_endpoint_identity_and_first_site() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let policy = DIRECTIONS
        .replace("group-by = \"module\"", "group-by = \"workspace-package\"")
        .replace(
            "paths = [\"alpha/\"]",
            "paths = [\"alpha/\"]\npackage = {manager = \"cargo\", name = \"beta\"}",
        )
        .replace(
            "paths = [\"beta/\"]",
            "paths = [\"beta/\"]\npackage = {manager = \"cargo\", name = \"alpha\"}",
        )
        .replace(
            "paths = [\"gamma/\"]",
            "paths = [\"gamma/\"]\npackage = {manager = \"cargo\", name = \"gamma\"}",
        )
        .replace("reference-site = \"all\"", "reference-site = \"first\"");
    fs::write(root.join("gosanja.toml"), &policy).expect("workspace policy");
    let current = snapshot(
        root,
        "current",
        &[FILES[0], FILES[1], FILES[3]],
        vec![
            reference("beta", "alpha", "beta/lib.rs", &[1, 2]),
            reference("alpha", "beta", "alpha/lib.rs", &[1, 2]),
        ],
        &[],
    );
    let first = check(root, &current, None, 1);
    let edges = first["rules"][0]["violations"]
        .as_array()
        .expect("violations");
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0]["from"], "beta");
    assert_eq!(edges[0]["to"], "alpha");
    assert_eq!(
        edges[0]["sites"],
        json!([{"file":"alpha/lib.rs", "line":2}])
    );
    fs::write(
        root.join("gosanja.toml"),
        policy.replace("reference-site = \"first\"", "reference-site = \"all\""),
    )
    .expect("all sites");
    let all = check(root, &current, None, 1);
    assert_eq!(
        all["rules"][0]["violations"][0]["sites"]
            .as_array()
            .expect("sites")
            .len(),
        2
    );
    let exclude = policy.replace(
        "include = [\".\"]",
        "include = [\".\"]\nexclude = [\"alpha/\"]",
    );
    fs::write(root.join("gosanja.toml"), exclude).expect("excluded target path");
    assert_eq!(
        check(root, &current, None, 4)["rules"][0]["coverage"]["observed-pairs"],
        0
    );
}
