use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::fs::symlink;

use super::support::{Fake, RUST, World, install_in, permissions_bind, strings, write_fake};

#[test]
fn the_first_copy_of_a_name_is_the_adapter() {
    let mut world = World::new();
    let second = world.dir("second");
    world.search.push(second.clone().into_os_string());
    install_in(&world.adapters(), "rust", "first", &Fake::markers(RUST));
    install_in(&second, "rust", "second", &Fake::markers(RUST));
    let root = world.project("project");
    let run = world.index(&root, &world.base().join("out"));
    run.expect(0);
    assert_eq!(run.record("first"), strings(&["describe", "index"]));
    assert_eq!(run.record("second"), Vec::<String>::new());

    // GOSANJA_ADAPTER_PATH, then the directory of the executable, then PATH.
    drop(world);
    let world = World::new();
    install_in(
        &world.adapters(),
        "rust",
        "adapter-path",
        &Fake::markers(RUST),
    );
    install_in(&world.bin, "rust", "executable", &Fake::markers(RUST));
    install_in(&world.tools, "rust", "path", &Fake::markers(RUST));
    let root = world.project("project");
    let run = world.index(&root, &world.base().join("out"));
    run.expect(0);
    assert_eq!(run.record("adapter-path"), strings(&["describe", "index"]));
    assert_eq!(run.record("executable"), Vec::<String>::new());
    assert_eq!(run.record("path"), Vec::<String>::new());
    fs::remove_file(world.adapters().join("gosanja-adapter-rust")).expect("rm");
    let run = world.index(&root, &world.base().join("out2"));
    run.expect(0);
    assert_eq!(run.record("executable"), strings(&["describe", "index"]));
    assert_eq!(run.record("path"), Vec::<String>::new());
}

#[test]
fn an_unusable_first_copy_hides_every_later_one() {
    let mut world = World::new();
    let second = world.dir("second");
    world.search.push(second.clone().into_os_string());
    let first = install_in(
        &world.adapters(),
        "rust",
        "first",
        &Fake::markers(RUST).mode("old-contract"),
    );
    install_in(&second, "rust", "second", &Fake::markers(RUST));
    let root = world.project("project");
    let run = world.index(&root, &world.base().join("out"));
    run.expect(2)
        .says(&first.to_string_lossy())
        .says("no usable adapter is installed");
    assert_eq!(run.record("second"), Vec::<String>::new());
}

#[test]
fn an_unreadable_search_directory_stops_discovery_before_anything_runs() {
    let mut world = World::new();
    if !permissions_bind(&world) {
        return;
    }
    let ahead = world.dir("ahead");
    let locked = world.dir("locked");
    let later = world.dir("later");
    world.search = vec![
        ahead.clone().into_os_string(),
        locked.clone().into_os_string(),
        later.clone().into_os_string(),
    ];
    install_in(&ahead, "watcher", "watcher", &Fake::default());
    install_in(&later, "rust", "rust", &Fake::markers(RUST));
    let root = world.project("project");
    let out = world.base().join("out");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("chmod");
    let runs = [
        world.index(&root, &out),
        world.index_with("rust".as_ref(), &root, &out),
        world.list(),
    ];
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).expect("chmod");
    for run in &runs {
        run.expect(3).says(&locked.to_string_lossy());
        assert_eq!(run.record("rust"), Vec::<String>::new());
        assert_eq!(run.record("watcher"), Vec::<String>::new());
    }
    assert!(!out.exists());
}

#[test]
fn a_file_with_an_adapter_name_that_cannot_be_inspected_stops_discovery() {
    let mut world = World::new();
    let second = world.dir("second");
    world.search.push(second.clone().into_os_string());
    let looping = world.adapters().join("gosanja-adapter-rust");
    symlink(&looping, &looping).expect("a link to itself");
    install_in(&second, "rust", "second", &Fake::markers(RUST));
    let root = world.project("project");
    let run = world.index(&root, &world.base().join("out"));
    run.expect(3).says(&looping.to_string_lossy());
    assert_eq!(run.record("second"), Vec::<String>::new());

    fs::remove_file(&looping).expect("rm");
    symlink("absent", &looping).expect("a dangling link");
    let run = world.index(&root, &world.base().join("out"));
    run.expect(0);
    assert_eq!(run.record("second"), strings(&["describe", "index"]));

    // A link whose target runs through a regular file dangles as well.
    fs::remove_file(&looping).expect("rm");
    fs::write(world.adapters().join("regular"), "a file\n").expect("write");
    symlink("regular/child", &looping).expect("a dangling link");
    let run = world.index(&root, &world.base().join("out-2"));
    run.expect(0);
    assert_eq!(run.record("second"), strings(&["describe", "index"]));
}

#[test]
fn empty_and_relative_entries_are_ignored_and_one_with_a_space_is_searched() {
    let mut world = World::new();
    let spaced = world.dir("with space");
    world.dir("relative");
    install_in(
        &world.base().join("relative"),
        "relative",
        "relative",
        &Fake::default(),
    );
    install_in(&world.base(), "here", "here", &Fake::default());
    install_in(&spaced, "spaced", "spaced", &Fake::default());
    world.search = vec![OsString::new(), "relative".into(), spaced.into_os_string()];
    let run = world.list();
    run.expect(0);
    let stdout = run.stdout();
    assert!(stdout.starts_with("spaced "), "{stdout}");
    assert!(!stdout.contains("relative"), "{stdout}");
    assert!(!stdout.contains("here"), "{stdout}");
    assert_eq!(run.record("relative"), Vec::<String>::new());
    assert_eq!(run.record("here"), Vec::<String>::new());
}

#[test]
fn search_entries_that_are_no_directory_are_ignored() {
    let mut world = World::new();
    world.install("rust", &Fake::default());
    let file = world.base().join("a-file");
    fs::write(&file, "not a directory\n").expect("write");
    world.search = vec![
        world.base().join("missing").into_os_string(),
        file.clone().into_os_string(),
        file.join("child").into_os_string(),
        world.adapters().into_os_string(),
    ];
    let run = world.list();
    run.expect(0);
    assert!(run.stdout().starts_with("rust "), "{}", run.stdout());
}

#[test]
fn a_search_entry_that_cannot_be_inspected_stops_discovery() {
    let mut world = World::new();
    if !permissions_bind(&world) {
        return;
    }
    world.install("rust", &Fake::markers(RUST));
    let locked = world.dir("locked");
    let behind = locked.join("inner");
    world.search.insert(0, behind.clone().into_os_string());
    let root = world.project("project");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("chmod");
    let runs = [world.list(), world.index(&root, &world.base().join("out"))];
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).expect("chmod");
    for run in &runs {
        run.expect(3).says(&behind.to_string_lossy());
        assert_eq!(run.record("rust"), Vec::<String>::new());
    }
}

#[test]
fn only_executable_files_with_an_adapter_name_are_adapters() {
    let world = World::new();
    let adapters = world.adapters();
    let plain = world.install("plain", &Fake::default());
    fs::set_permissions(&plain, fs::Permissions::from_mode(0o644)).expect("chmod");
    fs::create_dir(adapters.join("gosanja-adapter-folder")).expect("mkdir");
    write_fake(
        &adapters.join("gosanja-adapter-x.sh"),
        "x",
        "x",
        &Fake::default(),
    );
    let target = world.dir("elsewhere").join("program");
    write_fake(&target, "linked", "linked", &Fake::default());
    symlink(&target, adapters.join("gosanja-adapter-linked")).expect("link");
    let run = world.list();
    run.expect(0);
    let names: Vec<_> = run
        .stdout()
        .lines()
        .filter(|l| !l.starts_with(' '))
        .map(|l| l.split(' ').next().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(names, strings(&["linked"]));
}
