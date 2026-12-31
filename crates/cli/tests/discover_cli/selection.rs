use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::fs::symlink;

use super::support::{
    Fake, GO, RUST, Run, World, install_in, listing, manifest, permissions_bind, refused_unchanged,
    strings, two_adapters, write_fake,
};

#[test]
fn automatic_choice_gives_the_snapshot_of_naming_the_adapter_and_asks_each_adapter_once() {
    let world = World::new();
    let rust = world.install("rust", &Fake::markers(RUST));
    world.install("go", &Fake::markers(GO));
    let root = world.project("project");
    let before = listing(&root);
    let (a, b) = (world.base().join("a"), world.base().join("b"));

    let automatic = world.index(&root, &a);
    automatic.expect(0);
    assert_eq!(automatic.record("rust"), strings(&["describe", "index"]));
    assert_eq!(automatic.record("go"), strings(&["describe"]));

    let explicit = world.index_with(rust.as_os_str(), &root, &b);
    explicit.expect(0);
    assert_eq!(explicit.record("rust"), strings(&["describe", "index"]));
    assert_eq!(explicit.record("go"), Vec::<String>::new());

    world
        .run(&[
            "validate".as_ref(),
            a.as_os_str(),
            "--root".as_ref(),
            root.as_os_str(),
        ])
        .expect(0);
    assert_eq!(listing(&a), listing(&b));
    assert_eq!(manifest(&a)["scopes"][0]["adapter"]["name"], "rust");
    assert_eq!(listing(&root), before);
}

#[test]
fn a_describe_that_would_answer_differently_is_asked_once() {
    let world = World::new();
    world.install("rust", &Fake::markers(RUST).mode("changed-describe"));
    let root = world.project("project");
    let run = world.index(&root, &world.base().join("out"));
    run.expect(0);
    assert_eq!(run.record("rust"), strings(&["describe", "index"]));
}

#[test]
fn the_marker_decides_and_not_the_search_order() {
    let mut world = World::new();
    let first = world.dir("first");
    world.search.insert(0, first.clone().into_os_string());
    install_in(
        &first,
        "go",
        "go",
        &Fake {
            encoding: Some("utf-16".into()),
            ..Fake::markers(GO)
        },
    );
    world.install("rust", &Fake::markers(RUST));
    let root = world.project("project");
    let out = world.base().join("out");
    let run = world.index(&root, &out);
    run.expect(0);
    assert_eq!(run.record("rust"), strings(&["describe", "index"]));
    assert_eq!(run.record("go"), strings(&["describe"]));
    assert_eq!(manifest(&out)["scopes"][0]["adapter"]["name"], "rust");
}

#[test]
fn no_marker_present_names_every_usable_adapter_and_the_alternatives() {
    let (world, root, out) = two_adapters();
    let run = refused_unchanged(&world, &root, &out, 2);
    run.says("rust: markers Cargo.toml")
        .says("go: markers go.mod")
        .says("--adapter")
        .says("--scip");
    assert_eq!(run.record("rust"), strings(&["describe"]));
}

#[test]
fn a_root_without_a_marker_names_the_projects_below_it() {
    let (world, root, out) = two_adapters();
    let project = |folder: &str, file: &str| {
        fs::create_dir(root.join(folder)).expect("mkdir");
        fs::write(root.join(folder).join(file), "").expect("write");
    };
    project("server", "go.mod");
    refused_unchanged(&world, &root, &out, 2)
        .says("go: markers go.mod, found in server")
        .says(&format!("index it with --root {}/server", root.display()));
    project("agent", "go.mod");
    refused_unchanged(&world, &root, &out, 2)
        .says("go: markers go.mod, found in 2 folders such as agent")
        .says(
            "index one with --root <folder>, or several together with options such as:\n  \
             --scope go=agent --scope go=server\n",
        );
    project("core", "Cargo.toml");
    refused_unchanged(&world, &root, &out, 2)
        .says("rust: markers Cargo.toml, found in core")
        .says("\n  --scope go=agent --scope rust=core\n");
}

#[test]
fn nothing_usable_installed_is_said_so() {
    let world = World::new();
    let root = world.dir("project");
    fs::write(root.join("Cargo.toml"), "").expect("write");
    let out = world.base().join("out");
    world.snapshot(&root, &out);
    refused_unchanged(&world, &root, &out, 2).says("no usable adapter is installed");
    world.install("rust", &Fake::markers(RUST).mode("describe-failed"));
    let run = refused_unchanged(&world, &root, &out, 2);
    run.says("no usable adapter is installed");
    assert_eq!(run.record("rust"), strings(&["describe"]));
}

#[test]
fn a_marker_is_a_regular_file_after_following_links() {
    let (world, root, out) = two_adapters();
    fs::create_dir(root.join("Cargo.toml")).expect("mkdir");
    refused_unchanged(&world, &root, &out, 2).says("rust: markers Cargo.toml");
    fs::remove_dir(root.join("Cargo.toml")).expect("rmdir");
    symlink("absent", root.join("Cargo.toml")).expect("link");
    refused_unchanged(&world, &root, &out, 2).says("rust: markers Cargo.toml");
    fs::remove_file(root.join("Cargo.toml")).expect("unlink");
    // A target that runs through a regular file does not exist either.
    symlink("README/child", root.join("Cargo.toml")).expect("link");
    refused_unchanged(&world, &root, &out, 2).says("rust: markers Cargo.toml");
    fs::remove_file(root.join("Cargo.toml")).expect("unlink");
    symlink("README", root.join("Cargo.toml")).expect("link");
    let run = world.index(&root, &out);
    run.expect(0);
    assert_eq!(run.record("rust"), strings(&["describe", "index"]));
}

#[test]
fn several_candidates_are_named_in_name_order() {
    let (world, root, out) = two_adapters();
    fs::write(root.join("Cargo.toml"), "").expect("write");
    fs::write(root.join("go.mod"), "").expect("write");
    let run = refused_unchanged(&world, &root, &out, 2);
    run.says("go, rust")
        .says("--scope go=. --scope rust=.")
        .says("--adapter");
    assert_eq!(run.record("rust"), strings(&["describe"]));
    assert_eq!(run.record("go"), strings(&["describe"]));

    let named = world.index_with("go".as_ref(), &root, &out);
    named.expect(0);
    assert_eq!(named.record("go"), strings(&["describe", "index"]));
    assert_eq!(named.record("rust"), Vec::<String>::new());
}

#[test]
fn an_adapter_with_two_present_markers_is_one_candidate() {
    let world = World::new();
    world.install("rust", &Fake::markers(r#"["Cargo.toml","index.scip"]"#));
    let root = world.project("project");
    let run = world.index(&root, &world.base().join("out"));
    run.expect(0);
    assert_eq!(run.record("rust"), strings(&["describe", "index"]));
}

#[test]
fn names_and_paths_given_to_adapter() {
    let (world, root, out) = two_adapters();
    let searched = world.adapters().to_string_lossy().into_owned();
    let (project, snapshot) = (listing(&root), listing(&out));
    let unchanged = || {
        assert_eq!(listing(&root), project);
        assert_eq!(listing(&out), snapshot);
    };
    // Every tier of the search order is named: GOSANJA_ADAPTER_PATH, the executable's
    // directory and PATH.
    world
        .index_with("python".as_ref(), &root, &out)
        .expect(2)
        .says(&searched)
        .says(&world.bin.to_string_lossy())
        .says(&world.tools.to_string_lossy());
    unchanged();
    world
        .index_with("Rust".as_ref(), &root, &out)
        .expect(2)
        .says(&searched);
    unchanged();
    // A bare word that is a program on `PATH` but no installed adapter is not run.
    write_fake(&world.tools.join("frob"), "frob", "frob", &Fake::default());
    let bare = world.index_with("frob".as_ref(), &root, &out);
    bare.expect(2);
    assert_eq!(bare.record("frob"), Vec::<String>::new());
    unchanged();
    // A path still names a program, installed or not.
    let elsewhere = world.dir("elsewhere");
    let program = install_in(&elsewhere, "rust", "elsewhere", &Fake::markers(RUST));
    let by_path = world.index_with(program.as_os_str(), &root, &out);
    by_path.expect(0);
    assert_eq!(by_path.record("elsewhere"), strings(&["describe", "index"]));
    assert_eq!(by_path.record("rust"), Vec::<String>::new());
}

#[test]
fn an_adapter_without_markers_runs_only_when_named() {
    let world = World::new();
    world.install("plain", &Fake::default());
    let root = world.project("project");
    let out = world.base().join("out");
    world.snapshot(&root, &out);
    refused_unchanged(&world, &root, &out, 2).says("plain: no markers");
    let named = world.index_with("plain".as_ref(), &root, &out);
    named.expect(0);
    assert_eq!(named.record("plain"), strings(&["describe", "index"]));
}

#[test]
fn a_missing_required_tool_does_not_affect_the_choice() {
    let world = World::new();
    world.install(
        "rust",
        &Fake {
            requires: Some(r#"[{"tool":"absent-tool","version":"1"}]"#.into()),
            ..Fake::markers(RUST)
        },
    );
    let root = world.project("project");
    let run = world.index(&root, &world.base().join("out"));
    run.expect(0);
    assert_eq!(run.record("rust"), strings(&["describe", "index"]));
}

#[test]
fn a_marker_that_cannot_be_inspected_decides_nothing() {
    let (world, root, out) = two_adapters();
    fs::write(root.join("go.mod"), "").expect("write");
    symlink("Cargo.toml", root.join("Cargo.toml")).expect("a link to itself");
    let run = refused_unchanged(&world, &root, &out, 3);
    run.says(&root.join("Cargo.toml").to_string_lossy());
    assert!(!run.record("go").contains(&"index".to_owned()));

    drop(world);
    let world = World::new();
    let root = world.project("project");
    symlink("loop", root.join("loop")).expect("a link to itself");
    let out = world.base().join("out");
    world.snapshot(&root, &out);
    for markers in [r#"["Cargo.toml","loop"]"#, r#"["loop","Cargo.toml"]"#] {
        world.install("rust", &Fake::markers(markers));
        let run = refused_unchanged(&world, &root, &out, 3);
        run.says(&root.join("loop").to_string_lossy());
        assert_eq!(run.record("rust"), strings(&["describe"]), "{markers}");
    }
}

#[test]
fn the_root_is_checked_before_any_adapter_is_described() {
    let (world, root, out) = two_adapters();
    let snapshot = listing(&out);
    let quiet = |run: &Run| {
        assert_eq!(run.record("rust"), Vec::<String>::new());
        assert_eq!(run.record("go"), Vec::<String>::new());
        assert_eq!(listing(&out), snapshot);
    };
    let missing = world.base().join("missing");
    let run = world.index(&missing, &out);
    run.expect(3).says(&missing.to_string_lossy());
    quiet(&run);
    assert!(!missing.exists());

    let file = root.join("README");
    let before = fs::read(&file).expect("read");
    let run = world.index(&file, &out);
    // Said as such, not as a failed lookup inside it.
    run.expect(3)
        .says(&format!("the root {} is not a directory", file.display()));
    quiet(&run);
    assert_eq!(fs::read(&file).expect("read"), before);

    if !permissions_bind(&world) {
        return;
    }
    fs::write(root.join("Cargo.toml"), "").expect("write");
    let project = listing(&root);
    fs::set_permissions(&root, fs::Permissions::from_mode(0o600)).expect("chmod");
    let run = world.index(&root, &out);
    let mode = fs::metadata(&root).expect("stat").permissions().mode() & 0o777;
    fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).expect("chmod");
    run.expect(3).says(&root.to_string_lossy());
    assert_eq!(mode, 0o600);
    quiet(&run);
    assert_eq!(listing(&root), project);
}

#[test]
fn a_root_that_can_be_searched_but_not_read_still_chooses() {
    let world = World::new();
    world.install("rust", &Fake::markers(RUST));
    if !permissions_bind(&world) {
        return;
    }
    let root = world.project("project");
    fs::set_permissions(&root, fs::Permissions::from_mode(0o300)).expect("chmod");
    let run = world.index(&root, &world.base().join("out"));
    fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).expect("chmod");
    run.expect(0);
    assert_eq!(run.record("rust"), strings(&["describe", "index"]));
}
