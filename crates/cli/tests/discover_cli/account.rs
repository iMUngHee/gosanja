//! What a successful `index` says on its standard output.
use std::ffi::OsStr;
use std::fs;
use std::path::Path;

use super::support::{Fake, GO, RUST, Run, World, repository};

/// The account of one run over a copy of `fixtures/rust-basic`.
fn account(fake: &Fake) -> (World, Run) {
    let world = World::new();
    let root = world.project("project");
    world.install("rust", fake);
    let run = world.index(&root, &world.base().join("out"));
    run.expect(0);
    (world, run)
}

fn in_mode(mode: &str) -> String {
    account(&Fake::markers(RUST).mode(mode)).1.stdout()
}

#[track_caller]
fn has_line(text: &str, line: &str) {
    assert!(text.lines().any(|l| l == line), "{line:?} not in:\n{text}");
}

#[test]
fn a_run_names_the_snapshot_its_size_and_where_it_came_from() {
    let (world, run) = account(&Fake {
        context: Some(r#"{"target":"linux-amd64","features":["fast","tls"]}"#.to_owned()),
        ..Fake::markers(RUST)
    });
    // Four of the thirteen entities are containers that the index names and does not define.
    let first = format!(
        "{}: 2 files, 9 definitions, 27 relations (rust, linux-amd64 with fast,tls)",
        world.base().join("out").display(),
    );
    has_line(&run.stdout(), &first);
}

#[test]
fn a_map_that_lacks_no_file_build_or_layer_says_so() {
    let text = in_mode("good");
    has_line(&text, "No file, build or layer is reported missing.");
    assert!(!text.contains("Not in it:"), "{text}");
}

#[test]
fn a_layer_that_gave_nothing_is_named_with_the_reason() {
    for (mode, line) in [
        (
            "not-offered",
            "  the syntax layer, which the adapter does not offer",
        ),
        (
            "reported-a",
            "  the syntax layer, which failed (parser-failed)",
        ),
        ("no-status", "  the syntax layer, which failed (no-status)"),
        ("no-file", "  the syntax layer, which failed (file-missing)"),
        (
            "failing-calls",
            "  the calls layer, which failed (probe-calls-error)",
        ),
    ] {
        let text = in_mode(mode);
        has_line(&text, "Not in it:");
        has_line(&text, line);
        assert!(!text.contains("is reported missing"), "{mode}:\n{text}");
    }
}

#[test]
fn files_an_adapter_leaves_out_are_counted_by_layer_with_an_example() {
    let text = in_mode("skipped");
    for line in [
        "  some facts of the base layer in 1 file (unreadable), src/views.rs",
        "  some facts of the syntax layer in 1 file (parse-error, unreadable), src/views.rs",
        "  some facts of the calls layer in 1 file (unreadable), absent.rs",
    ] {
        has_line(&text, line);
    }
}

#[test]
fn a_direct_index_says_which_layers_it_cannot_hold() {
    let world = World::new();
    let root = world.project("project");
    let out = world.base().join("out");
    let run = world.run(&[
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
    run.expect(0);
    assert_eq!(
        run.stdout(),
        format!(
            "{}: 2 files, 9 definitions, 27 relations\n\
             Not in it:\n  \
             the syntax, calls and build layers, which no SCIP index holds\n",
            out.display()
        )
    );
}

fn scoped(world: &World, root: &Path, scopes: &[&str]) -> Run {
    let out = world.base().join("out");
    let mut args: Vec<&OsStr> = vec![
        "index".as_ref(),
        "--root".as_ref(),
        root.as_os_str(),
        "--out".as_ref(),
        out.as_os_str(),
    ];
    for scope in scopes {
        args.extend(["--scope".as_ref(), OsStr::new(*scope)]);
    }
    world.run(&args)
}

#[test]
fn a_map_of_several_scopes_names_the_scope_that_lacks_something() {
    let world = World::new();
    let root = world.project("project");
    for name in ["failing", "partial"] {
        fs::create_dir(root.join(name)).expect("mkdir");
        fs::copy(root.join("Cargo.toml"), root.join(name).join("Cargo.toml")).expect("copy");
    }
    world.install("rust", &Fake::markers(RUST));
    world.install("go", &Fake::markers(GO).mode("failed-base-message"));
    world.install("ts", &Fake::markers(RUST).mode("reported-a"));
    let run = scoped(
        &world,
        &root,
        &["rust=.", "go=absent", "go=failing", "ts=partial"],
    );
    run.expect(0).says("lockfile-missing");
    let text = run.stdout();
    let counts = "2 files, 9 definitions, 27 relations (rust, ts)";
    assert!(
        text.lines().next().is_some_and(|l| l.ends_with(counts)),
        "{text}"
    );
    for line in [
        "  everything of go=absent (scope-root-missing)",
        "  everything of go=failing (adapter-index-failed)",
        "  the syntax layer of ts=partial, which failed (parser-failed)",
    ] {
        has_line(&text, line);
    }
}

#[test]
fn a_file_that_another_scope_has_is_not_told_as_unaccounted_for() {
    let world = World::new();
    let root = world.project("project");
    fs::create_dir_all(root.join("sub/src")).expect("mkdir");
    for file in ["Cargo.toml", "src/lib.rs", "src/views.rs"] {
        fs::copy(root.join(file), root.join("sub").join(file)).expect("copy");
    }
    world.install("rust", &Fake::markers(RUST).mode("unobserved"));
    world.install("ts", &Fake::markers(RUST));
    let run = scoped(&world, &root, &["rust=.", "ts=sub"]);
    run.expect(0);
    let text = run.stdout();
    has_line(
        &text,
        "  1 source file of rust=. that the adapter found and could not account for, tools/gen.rs",
    );
    assert!(!text.contains("sub/src/lib.rs"), "{text}");
}

#[cfg(target_os = "linux")]
#[test]
fn a_map_that_nobody_can_read_about_is_written_all_the_same() {
    let world = World::new();
    let root = world.project("project");
    world.install("rust", &Fake::markers(RUST));
    let out = world.base().join("out");
    let args: [&OsStr; 5] = [
        "index".as_ref(),
        "--root".as_ref(),
        root.as_os_str(),
        "--out".as_ref(),
        out.as_os_str(),
    ];
    let run = world.run_with(&args, |command| {
        let full = fs::OpenOptions::new().write(true).open("/dev/full");
        command.stdout(full.expect("a device without space"));
    });
    run.expect(0).says("No space left on device");
    assert!(out.join("manifest.json").is_file());
}
