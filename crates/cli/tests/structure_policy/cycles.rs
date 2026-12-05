use serde_json::json;
use std::fs;

use super::support::{
    CYCLES, FILES, check, check_report, explain, reference, snapshot, update_manifest,
};

#[test]
fn cycle_comparison() {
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
            reference("gamma", "delta", "gamma/lib.rs", &[1]),
            reference("delta", "gamma", "delta/lib.rs", &[1]),
        ],
        &[],
    );
    let report = check_report(root, &after, Some(&before), 0, Some("check-cycle.json"));
    let comparison = &report["rules"][0]["comparison"];
    assert_eq!(
        comparison["added-components"],
        json!([["delta/lib.rs", "gamma/lib.rs"]])
    );
    assert_eq!(
        comparison["removed-components"],
        json!([["alpha/lib.rs", "beta/lib.rs"]])
    );
    assert_eq!(
        check_report(root, &after, None, 4, Some("check-held.json"))["status"],
        "indeterminate"
    );
    update_manifest(&before, |manifest| {
        manifest["scopes"][0]["indexers"][0]["version"] = json!("2.0.0");
    });
    assert_eq!(
        check(root, &after, Some(&before), 4)["status"],
        "indeterminate"
    );
}

#[test]
fn nodes_in_cycles_take_precedence_over_internal_edges() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    fs::write(root.join("gosanja.toml"), CYCLES).expect("policy");
    let ring = ["alpha", "beta", "gamma", "delta"];
    let before = snapshot(
        root,
        "before",
        FILES,
        ring.iter()
            .zip(ring.iter().cycle().skip(1))
            .map(|(&from, &to)| {
                reference(
                    from,
                    to,
                    FILES.iter().find(|file| file.0 == from).expect("file").1,
                    &[1],
                )
            })
            .collect(),
        &[],
    );
    let dense = &FILES[..3];
    let after = snapshot(
        root,
        "after",
        FILES,
        dense
            .iter()
            .flat_map(|&(from, path)| {
                dense
                    .iter()
                    .filter(move |&&(to, _)| to != from)
                    .map(move |&(to, _)| reference(from, to, path, &[1]))
            })
            .collect(),
        &[],
    );
    let report = check(root, &after, Some(&before), 0);
    let comparison = &report["rules"][0]["comparison"];
    assert_eq!(
        comparison["previous"],
        json!({"nodes-in-cycles":4,"edges-in-cycles":4})
    );
    assert_eq!(
        comparison["current"],
        json!({"nodes-in-cycles":3,"edges-in-cycles":6})
    );
    let report = check_report(
        root,
        &before,
        Some(&after),
        1,
        Some("check-cycle-regression.json"),
    );
    let violation = &report["rules"][0]["violations"][0];
    assert_eq!(violation["kind"], "cycle-regression");
    assert_eq!(violation["remaining-cycle-edges"], 0);
    let cycle = violation["cycle"].as_array().expect("cycle evidence");
    assert_eq!(cycle.len(), 4);
    for (edge, next) in cycle.iter().zip(cycle.iter().cycle().skip(1)) {
        assert_eq!(edge["to"], next["from"]);
        assert_eq!(edge["sites"][0]["line"], 2);
    }
}

#[test]
fn groups_an_exact_file_and_directory_prefix_without_hiding_the_file_cycle() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let files = [
        ("foo", "src/foo.rs"),
        ("part", "src/foo/part.rs"),
        ("other", "src/foobar/other.rs"),
    ];
    let previous = snapshot(root, "previous", &files, Vec::new(), &[]);
    let current = snapshot(
        root,
        "current",
        &files,
        vec![
            reference("foo", "part", "src/foo.rs", &[1]),
            reference("part", "foo", "src/foo/part.rs", &[2]),
        ],
        &[],
    );
    let modules = r#"
[[module]]
name = "foo"
paths = ["src/foo.rs", "src/foo/"]
[[module]]
name = "other"
paths = ["src/foobar/"]
"#;
    fs::write(
        root.join("gosanja.toml"),
        CYCLES.replace("group-by = \"file\"", "group-by = \"module\"") + modules,
    )
    .expect("module policy");
    let report = check(root, &current, Some(&previous), 0);
    assert_eq!(
        report["rules"][0]["comparison"]["added-components"],
        json!([])
    );
    assert_eq!(
        explain(root, &current, "foo")["modules"][0]["files"],
        json!(["src/foo.rs", "src/foo/part.rs"])
    );

    fs::write(root.join("gosanja.toml"), CYCLES).expect("file policy");
    let report = check(root, &current, Some(&previous), 1);
    assert_eq!(
        report["rules"][0]["comparison"]["added-components"],
        json!([["src/foo.rs", "src/foo/part.rs"]])
    );
}
