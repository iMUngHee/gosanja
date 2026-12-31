use std::ffi::OsStr;
use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use super::support::{Fake, RUST, Run, World, listing, repository, strings};

const BOTH: &str = r#"["target","features"]"#;

/// An adapter that offers `selects` and reports `context`.
fn offering(selects: &str, context: &str) -> Fake {
    Fake {
        selects: Some(selects.to_owned()),
        context: Some(context.to_owned()),
        ..Fake::markers(RUST)
    }
}

fn index(world: &World, root: &Path, out: &Path, options: &[&str]) -> Run {
    let mut args: Vec<&OsStr> = vec![
        "index".as_ref(),
        "--root".as_ref(),
        root.as_os_str(),
        "--out".as_ref(),
        out.as_os_str(),
    ];
    args.extend(options.iter().map(|option| OsStr::new(*option)));
    world.run(&args)
}

fn manifest(directory: &Path) -> Value {
    serde_json::from_slice(&fs::read(directory.join("manifest.json")).expect("read a manifest"))
        .expect("a manifest")
}

#[test]
fn the_selected_build_reaches_the_adapter_and_the_snapshot() {
    let world = World::new();
    let root = world.project("project");
    let out = world.base().join("out");
    world.install(
        "rust",
        &offering(
            BOTH,
            r#"{"target":"windows-amd64","features":["fast","tls"]}"#,
        ),
    );
    let options = [
        "--features",
        "tls,fast",
        "--layers",
        "base",
        "--target",
        "windows-amd64",
    ];
    let run = index(&world, &root, &out, &options);
    run.expect(0);
    let argv = run.record("rust.argv");
    assert_eq!(
        argv[argv.len() - 6..],
        strings(&[
            "--layers",
            "base",
            "--target",
            "windows-amd64",
            "--features",
            "fast,tls"
        ])
    );
    let context = json!({"target": "windows-amd64", "features": ["fast", "tls"]});
    assert_eq!(manifest(&out)["scopes"][0]["context"], context);
    world.run(&["validate".as_ref(), out.as_os_str()]).expect(0);
}

#[test]
fn an_adapter_reports_its_own_build_without_being_asked() {
    let world = World::new();
    let root = world.project("project");
    let out = world.base().join("out");
    world.install("rust", &offering(BOTH, r#"{"target":"linux-amd64"}"#));
    let run = index(&world, &root, &out, &[]);
    run.expect(0);
    assert!(!run.record("rust.argv").contains(&"--target".to_owned()));
    let context = json!({"target": "linux-amd64"});
    assert_eq!(manifest(&out)["scopes"][0]["context"], context);
}

#[test]
fn a_choice_the_adapter_does_not_offer_is_refused_before_it_runs() {
    let world = World::new();
    let root = world.project("project");
    let out = world.base().join("out");
    world.snapshot(&root, &out);
    let previous = listing(&out);
    for (offered, options, missing) in [
        ("[]", ["--target", "linux-amd64"], "--target"),
        (r#"["target"]"#, ["--features", "tls"], "--features"),
        (r#"["features"]"#, ["--target", "linux-amd64"], "--target"),
    ] {
        world.install("rust", &offering(offered, r#"{"target":"linux-amd64"}"#));
        let run = index(&world, &root, &out, &options);
        run.expect(2)
            .says(&format!("the adapter rust does not offer {missing}"));
        assert_eq!(run.record("rust"), strings(&["describe"]));
    }
    assert_eq!(listing(&out), previous);
}

#[test]
fn a_run_that_shows_another_build_than_the_selected_one_fails() {
    let world = World::new();
    let root = world.project("project");
    let out = world.base().join("out");
    for (reported, options) in [
        (
            Some(r#"{"target":"linux-amd64"}"#),
            ["--target", "windows-amd64"],
        ),
        (Some(r#"{"target":"linux-amd64"}"#), ["--features", "tls"]),
        (None, ["--target", "linux-amd64"]),
    ] {
        let mut fake = offering(BOTH, "");
        fake.context = reported.map(str::to_owned);
        world.install("rust", &fake);
        index(&world, &root, &out, &options)
            .expect(3)
            .says("the adapter reports another build than the selected one");
    }
    world.install(
        "rust",
        &offering(BOTH, r#"{"target":"linux-amd64","features":["b","a"]}"#),
    );
    index(&world, &root, &out, &[])
        .expect(3)
        .says("the features of the context are not sorted");
    assert!(!out.exists());
}

#[test]
fn a_selection_nothing_can_honour_is_a_usage_error() {
    let world = World::new();
    let root = world.project("project");
    let out = world.base().join("out");
    let scip = repository().join("fixtures/rust-basic/index.scip");
    let scip = scip.to_str().expect("a UTF-8 path");
    world.install("rust", &offering(BOTH, r#"{"target":"linux-amd64"}"#));
    for (options, message) in [
        (
            vec!["--target", "linux-amd64", "--scip", scip],
            "--target cannot be combined with --scope or --scip",
        ),
        (
            vec![
                "--features",
                "a",
                "--scope",
                "rust=.",
                "--scope",
                "rust=src",
            ],
            "--features cannot be combined with --scope or --scip",
        ),
        (vec!["--target", "linux amd64"], "invalid target"),
        (vec!["--features", ""], "invalid feature"),
        (vec!["--features", "a,,b"], "invalid feature"),
        (vec!["--features", "a,b,a"], "duplicate feature"),
    ] {
        let run = index(&world, &root, &out, &options);
        run.expect(2).says(message);
        assert_eq!(run.record("rust"), Vec::<String>::new());
    }
    assert!(!out.exists());
}
