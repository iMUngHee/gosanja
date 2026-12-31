use std::ffi::OsStr;
use std::fs;
use std::path::Path;

use super::support::{Fake, GO, RUST, World, listing, repository, strings};

#[test]
fn explicit_sources_start_no_other_adapter() {
    let world = World::new();
    world.install("go", &Fake::markers(GO));
    world.install("watcher", &Fake::markers(RUST));
    let root = world.project("project");
    fs::write(root.join("go.mod"), "").expect("write");
    let out = world.base().join("out");
    let go = world.adapters().join("gosanja-adapter-go");
    for run in [
        world.index_with("go".as_ref(), &root, &out),
        world.describe("go".as_ref()),
        world.index_with(go.as_os_str(), &root, &out),
    ] {
        run.expect(0);
        assert_eq!(run.record("watcher"), Vec::<String>::new());
    }
    let scip = world.run(&[
        "index".as_ref(),
        "--scip".as_ref(),
        repository()
            .join("fixtures/rust-basic/index.scip")
            .as_os_str(),
        "--root".as_ref(),
        root.as_os_str(),
        "--out".as_ref(),
        out.as_os_str(),
    ]);
    scip.expect(0);
    assert_eq!(scip.record("watcher"), Vec::<String>::new());
    assert_eq!(scip.record("go"), Vec::<String>::new());
}

#[test]
fn no_index_source_with_no_installed_adapters_is_a_refusal() {
    let world = World::new();
    let root = world.dir("project");
    let out = world.base().join("snapshot");
    world
        .index(&root, &out)
        .expect(2)
        .says("no usable adapter is installed");
    assert!(!out.exists());
}

#[test]
fn a_failed_base_under_automatic_choice_leaves_the_snapshot_alone() {
    let world = World::new();
    world.install("rust", &Fake::markers(RUST).mode("failed-base-code"));
    let root = world.project("project");
    let out = world.base().join("out");
    world.snapshot(&root, &out);
    let snapshot = listing(&out);

    let run = world.index(&root, &out);
    run.expect(3).says("base layer failed: lockfile-missing");
    assert_eq!(run.record("rust"), strings(&["describe", "index"]));
    assert_eq!(listing(&out), snapshot);

    let beneath = |out: &Path| {
        let cache = out.join("cache");
        world.run_with(
            &[
                "index".as_ref(),
                "--root".as_ref(),
                root.as_os_str(),
                "--out".as_ref(),
                out.as_os_str(),
            ],
            |command| {
                // The variable the engine reads its user cache directory from on this platform.
                if cfg!(target_os = "macos") {
                    command.env("HOME", &cache);
                } else if cfg!(target_os = "windows") {
                    command.env("LOCALAPPDATA", &cache);
                } else {
                    command.env("XDG_CACHE_HOME", &cache);
                }
            },
        )
    };
    let run = beneath(&out);
    run.expect(3).says("lies in the output");
    assert_eq!(run.record("rust"), Vec::<String>::new());
    assert_eq!(listing(&out), snapshot);

    let absent = world.base().join("absent");
    let run = beneath(&absent);
    run.expect(3).says("lies in the output");
    assert_eq!(run.record("rust"), Vec::<String>::new());
    assert!(!absent.exists());
}

#[test]
fn layer_lists_are_strict_and_do_not_participate_in_discovery() {
    let world = World::new();
    let rust = world.install("rust", &Fake::markers(RUST));
    let root = world.project("project");
    let index = |extra: &[&OsStr]| {
        let out = world.base().join("out");
        let mut args = vec![
            "index".as_ref(),
            "--root".as_ref(),
            root.as_os_str(),
            "--out".as_ref(),
            out.as_os_str(),
        ];
        args.extend_from_slice(extra);
        world.run(&args)
    };
    for (list, diagnostic) in [
        ("syntax", "must include \"base\""),
        ("base,base", "duplicate layer \"base\""),
        ("base,graph", "unknown layer \"graph\""),
        ("base,", "unknown layer \"\""),
        ("base, syntax", "unknown layer \" syntax\""),
        ("", "unknown layer \"\""),
    ] {
        let run = index(&["--layers".as_ref(), list.as_ref()]);
        run.expect(2).says(diagnostic);
        assert_eq!(run.record("rust"), Vec::<String>::new());
        assert!(!world.base().join("out").exists());
    }
    let run = index(&[
        "--layers".as_ref(),
        "base".as_ref(),
        "--scip".as_ref(),
        "index.scip".as_ref(),
    ]);
    run.expect(2).says("--scip and --layers cannot be combined");
    assert_eq!(run.record("rust"), Vec::<String>::new());

    let automatic = index(&["--layers".as_ref(), "calls,base".as_ref()]);
    automatic.expect(0);
    assert_eq!(automatic.record("rust"), strings(&["describe", "index"]));
    let explicit = index(&[
        "--adapter".as_ref(),
        rust.as_os_str(),
        "--layers".as_ref(),
        "base,calls".as_ref(),
    ]);
    explicit.expect(0);
    assert_eq!(explicit.record("rust"), strings(&["describe", "index"]));
    for run in [&automatic, &explicit] {
        assert_eq!(
            run.record("rust.argv")
                .iter()
                .rev()
                .take(2)
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["base,calls", "--layers"]
        );
    }
    world.install(
        "other",
        &Fake {
            layers: Some(r#"["base"]"#.into()),
            ..Fake::markers(RUST)
        },
    );
    let run = index(&["--layers".as_ref(), "base,calls".as_ref()]);
    run.expect(2)
        .says("several installed adapters have a marker file")
        .says("these options:\n  --scope other=. --scope rust=.\n");
    for name in ["rust", "other"] {
        assert_eq!(run.record(name), strings(&["describe"]));
    }

    world.install("other", &Fake::markers(RUST).mode("old-contract"));
    let run = index(&["--layers".as_ref(), "base,calls".as_ref()]);
    run.expect(0);
    assert_eq!(run.record("rust"), strings(&["describe", "index"]));
    assert_eq!(run.record("other"), strings(&["describe"]));
}
