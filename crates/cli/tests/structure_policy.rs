#[path = "structure_policy/builds.rs"]
mod builds;
#[path = "structure_policy/coverage.rs"]
mod coverage;
#[path = "structure_policy/cycles.rs"]
mod cycles;
#[path = "structure_policy/diagram.rs"]
mod diagram;
#[path = "structure_policy/directions.rs"]
mod directions;
#[path = "structure_policy/draft.rs"]
mod draft;
#[path = "structure_policy/explain.rs"]
mod explain;
#[path = "structure_policy/inputs.rs"]
mod inputs;
#[path = "structure_policy/listed_cycles.rs"]
mod listed_cycles;
#[path = "structure_policy/no_cycles.rs"]
mod no_cycles;
#[path = "structure_policy/review.rs"]
mod review;
#[path = "structure_policy/support.rs"]
mod support;
#[path = "structure_policy/test_marks.rs"]
mod test_marks;
#[path = "structure_policy/workspace.rs"]
mod workspace;

use std::fs;

use support::{CYCLES, assert_status, check, gosanja, reference, snapshot};

#[test]
fn scope_path_respects_a_directory_boundary_and_documented_policies_parse() {
    let tmp = tempfile::tempdir().expect("scratch");
    let root = tmp.path();
    let current = snapshot(
        root,
        "current",
        &[("inside", "src/lib.rs"), ("outside", "src-copy/lib.rs")],
        vec![reference("inside", "outside", "src/lib.rs", &[2])],
        &[],
    );
    let policy = CYCLES
        .replace("no-cycle-regression", "allowed-dependencies")
        .replace(
            "non-increasing = [\"nodes-in-cycles\", \"edges-in-cycles\"]",
            "allowed = []",
        )
        .replace("include = [\".\"]", "include = [\"src/\"]");
    fs::write(root.join("gosanja.toml"), policy).expect("scoped policy");
    let report = check(root, &current, None, 0);
    assert_eq!(report["rules"][0]["coverage"]["files"], 1);
    assert_eq!(report["rules"][0]["coverage"]["excluded-files"], 1);
    let docs = include_str!("../../../docs/structure-policy.md");
    let cycles = docs
        .split_once("```toml\n")
        .expect("example")
        .1
        .split_once("```")
        .expect("fence")
        .0;
    for policy in [include_str!("../../../gosanja.toml"), cycles] {
        fs::write(root.join("gosanja.toml"), policy).expect("documented policy");
        let output = gosanja(root, &["structure", "check", "unread-snapshot"]);
        assert_status(&output, 3);
    }
}
