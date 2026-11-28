//! The build-layer checks keep their Cargo directories across runs in the cache a run is given
//! with `GOSANJA_CACHE_DIR`. Each case runs the adapter with and without the cache, before and
//! after a change to the project, and requires that both publish the same; the adapter's own
//! notes on standard error say what the cache was used for.

use super::check_reuse::{LAYERS, LIB, Published, project, publish_with, write_index};
use super::*;
use std::os::unix::fs::PermissionsExt as _;
use std::time::SystemTime;

/// A build script that Cargo runs once and then finds fresh until `build.rs` changes.
const STABLE: &str = r#"use std::{env, fs, path::Path};
fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("gen.rs"), "pub fn g() {}").unwrap();
}
"#;

const LIB_ONLY: &[(&str, &str)] = &[("src/lib.rs", "pub fn kept() {}\n")];

fn cache_of(case: &Case) -> PathBuf {
    case.temp.path().join("build-cache")
}

fn run(case: &Case, name: &str, cache: Option<&Path>) -> Published {
    let mut adapter = case.adapter();
    if let Some(cache) = cache {
        adapter.env("GOSANJA_CACHE_DIR", cache);
    }
    publish_with(case, name, adapter)
}

#[track_caller]
fn assert_same(expected: &Published, actual: &Published) {
    assert_eq!(expected.layers(), actual.layers(), "{}", actual.log);
    for name in ["build.jsonl", "syntax.jsonl"] {
        assert_eq!(
            table(&expected.out, name),
            table(&actual.out, name),
            "{name}\n{}",
            actual.log
        );
    }
}

/// What the adapter said about one check in the cache.
#[derive(Debug, PartialEq, Eq)]
enum Note {
    /// The check ran there: how many units Cargo found fresh, and how many it compiled.
    Counted(usize, usize, usize),
    /// The check was not accepted, and why.
    Refused(usize, String),
}

fn notes(log: &str) -> Vec<Note> {
    log.lines()
        .filter_map(|line| line.strip_prefix("gosanja-adapter-rust: build check "))
        .filter_map(|line| {
            let (check, rest) = line.split_once(" in the cache: ")?;
            let check = check.parse().ok()?;
            let counts = rest.split_once(" reused, ").and_then(|(reused, compiled)| {
                Some((
                    reused.parse().ok()?,
                    compiled.strip_suffix(" compiled")?.parse().ok()?,
                ))
            });
            Some(match counts {
                Some((reused, compiled)) => Note::Counted(check, reused, compiled),
                None => Note::Refused(check, rest.to_owned()),
            })
        })
        .collect()
}

fn counted(log: &str) -> Vec<(usize, usize, usize)> {
    notes(log)
        .into_iter()
        .filter_map(|note| match note {
            Note::Counted(check, reused, compiled) => Some((check, reused, compiled)),
            Note::Refused(..) => None,
        })
        .collect()
}

fn checks_of(counts: &[(usize, usize, usize)]) -> Vec<usize> {
    counts.iter().map(|(check, _, _)| *check).collect()
}

/// The one refusal of a run, and the checks counted after it.
#[track_caller]
fn refused(published: &Published) -> (usize, String, Vec<(usize, usize, usize)>) {
    let notes = notes(&published.log);
    let at = notes
        .iter()
        .position(|note| matches!(note, Note::Refused(..)))
        .unwrap_or_else(|| panic!("no refusal\n{}", published.log));
    let Note::Refused(check, reason) = &notes[at] else {
        unreachable!()
    };
    let after: Vec<_> = notes[at + 1..]
        .iter()
        .map(|note| match note {
            Note::Counted(check, reused, compiled) => (*check, *reused, *compiled),
            Note::Refused(..) => panic!("a second refusal\n{}", published.log),
        })
        .collect();
    (*check, reason.clone(), after)
}

/// A refusal for units Cargo reported fresh although their inputs changed: how many.
#[track_caller]
fn changed_reported_fresh(reason: &str) -> usize {
    let (count, _) = reason
        .split_once(" changed units reported fresh")
        .unwrap_or_else(|| panic!("{reason}"));
    count.parse().unwrap()
}

#[track_caller]
fn assert_reused(published: &Published) {
    assert!(
        !notes(&published.log)
            .iter()
            .any(|note| matches!(note, Note::Refused(..))),
        "{}",
        published.log
    );
    assert!(!published.log.contains("starts empty"), "{}", published.log);
    let counts = counted(&published.log);
    assert_eq!(checks_of(&counts), [0, 1, 2, 3], "{}", published.log);
    assert!(counts[0].1 > 0, "{}", published.log);
}

/// The directory that holds the root's generations, beside its lock file.
fn entry(cache: &Path) -> PathBuf {
    let mut dirs: Vec<_> = fs::read_dir(cache)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    assert_eq!(dirs.len(), 1, "{dirs:?}");
    dirs.pop().unwrap()
}

fn current(cache: &Path) -> String {
    fs::read_to_string(entry(cache).join("current")).unwrap()
}

fn state(cache: &Path) -> Option<Value> {
    let bytes = fs::read(entry(cache).join("state.json")).ok()?;
    Some(serde_json::from_slice(&bytes).unwrap())
}

fn set_time(path: &Path, time: SystemTime) {
    fs::File::open(path).unwrap().set_modified(time).unwrap();
}

fn time_of(path: &Path) -> SystemTime {
    fs::metadata(path).unwrap().modified().unwrap()
}

/// Write `text` to `path` and give the file its modification time back.
fn write_keeping_time(path: &Path, text: &str) {
    let time = time_of(path);
    fs::write(path, text).unwrap();
    set_time(path, time);
}

/// Add `mod extra;` to the library's root and the module file, admitted by the index; the
/// root keeps its modification time.
fn add_module_keeping_time(case: &Case) {
    write_keeping_time(
        &case.root.join("src/lib.rs"),
        "mod extra;\npub fn kept() {}\n",
    );
    fs::write(case.root.join("src/extra.rs"), "pub fn extra() {}\n").unwrap();
    write_index(case, &["src/lib.rs", "src/extra.rs"]);
}

fn has_row(published: &Published, file: &str) -> bool {
    table(&published.out, "build.jsonl")
        .iter()
        .any(|row| row["row"] == "file" && row["file"] == file)
}

/// Check 0's Cargo run in a copy of the current generation's directories at their own path,
/// times kept: its messages and its log. The directories themselves are put back as they were.
fn check_in_a_copy(case: &Case, cache: &Path) -> (Vec<Value>, String) {
    let checks = entry(cache).join(current(cache)).join("work/checks");
    let aside = case.temp.path().join("aside");
    fs::rename(&checks, &aside).unwrap();
    ok(&case
        .command(&case.bin.join("cp"))
        .arg("-a")
        .arg(&aside)
        .arg(&checks)
        .output()
        .unwrap());
    let sysroot = case
        .command(&case.bin.join("rustc"))
        .args(["--print", "sysroot"])
        .output()
        .unwrap();
    ok(&sysroot);
    let sysroot = String::from_utf8(sysroot.stdout).unwrap();
    let output = case
        .command(&case.bin.join("cargo"))
        .current_dir(&case.root)
        .args([
            "check",
            "--workspace",
            "--locked",
            "--message-format=json",
            "-v",
            "--all-targets",
        ])
        .env("RUSTC", Path::new(sysroot.trim()).join("bin/rustc"))
        .env("CARGO_TARGET_DIR", checks.join("target"))
        .env("CARGO_BUILD_BUILD_DIR", checks.join("build"))
        // The wrappers as the adapter's checks set them; without them Cargo builds the
        // script again.
        .env("RUSTC_WRAPPER", "")
        .env("RUSTC_WORKSPACE_WRAPPER", "")
        .output()
        .unwrap();
    fs::remove_dir_all(&checks).unwrap();
    fs::rename(&aside, &checks).unwrap();
    ok(&output);
    let messages = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    (messages, String::from_utf8(output.stderr).unwrap())
}

fn set_writable(dir: &Path, writable: bool) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let meta = fs::symlink_metadata(&path).unwrap();
        if meta.is_symlink() {
            continue;
        }
        if meta.is_dir() {
            set_writable(&path, writable);
        }
        let mode = meta.permissions().mode();
        let mode = if writable {
            mode | 0o200
        } else {
            mode & !0o222
        };
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    }
    let mode = fs::metadata(dir).unwrap().permissions().mode();
    let mode = if writable {
        mode | 0o200
    } else {
        mode & !0o222
    };
    fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn build_cache_a_warm_cache_gives_the_same_output() {
    let case = project(STABLE, LIB_ONLY);
    let cache = cache_of(&case);
    let plain = run(&case, "plain", None);
    assert!(notes(&plain.log).is_empty(), "{}", plain.log);
    let cold = run(&case, "cold", Some(&cache));
    assert!(cold.log.contains("starts empty"), "{}", cold.log);
    let warm = run(&case, "warm", Some(&cache));
    assert_reused(&warm);
    assert_same(&plain, &cold);
    assert_same(&plain, &warm);
    assert_eq!(warm.file("src/lib.rs")["targets"], json!([LIB]));
}

#[test]
fn build_cache_a_source_change_that_keeps_its_time_is_caught() {
    let case = project(STABLE, LIB_ONLY);
    let cache = cache_of(&case);
    let before = run(&case, "warm", Some(&cache));
    add_module_keeping_time(&case);
    let cached = run(&case, "cached", Some(&cache));
    let (check, reason, after) = refused(&cached);
    assert_eq!(check, 0, "{}", cached.log);
    assert!(changed_reported_fresh(&reason) >= 1, "{reason}");
    assert!(
        reason.contains("/probe-") && reason.contains(".d"),
        "{reason}"
    );
    assert_eq!(checks_of(&after), [0, 1, 2, 3], "{}", cached.log);
    let plain = run(&case, "plain", None);
    assert_same(&plain, &cached);
    assert!(!has_row(&before, "src/extra.rs"));
    assert_eq!(cached.file("src/extra.rs")["targets"], json!([LIB]));
}

/// A build script that sets `flagged` when `flag.txt` says `on`; the library includes
/// `src/extra.rs` only then.
const FLAGGED: &str = r#"fn main() {
    println!("cargo::rerun-if-changed=flag.txt");
    println!("cargo::rustc-check-cfg=cfg(flagged)");
    if std::fs::read_to_string("flag.txt").unwrap().trim() == "on" {
        println!("cargo::rustc-cfg=flagged");
    }
}
"#;

fn flagged() -> Case {
    let case = project(
        FLAGGED,
        &[
            (
                "src/lib.rs",
                "#[cfg(flagged)]\nmod extra;\npub fn kept() {}\n",
            ),
            ("src/extra.rs", "pub fn extra() {}\n"),
        ],
    );
    fs::write(case.root.join("flag.txt"), "off\n").unwrap();
    case
}

#[test]
fn build_cache_a_declared_script_input_that_keeps_its_time_is_caught() {
    let case = flagged();
    let cache = cache_of(&case);
    let before = run(&case, "warm", Some(&cache));
    write_keeping_time(&case.root.join("flag.txt"), "on\n");
    let cached = run(&case, "cached", Some(&cache));
    let (check, reason, after) = refused(&cached);
    assert_eq!(check, 0, "{}", cached.log);
    assert!(changed_reported_fresh(&reason) >= 1, "{reason}");
    assert!(
        reason.contains("the build script of path+file://"),
        "{reason}"
    );
    assert_eq!(checks_of(&after), [0, 1, 2, 3], "{}", cached.log);
    let plain = run(&case, "plain", None);
    assert_same(&plain, &cached);
    assert!(!has_row(&before, "src/extra.rs"));
    assert_eq!(cached.file("src/extra.rs")["targets"], json!([LIB]));
}

#[test]
fn build_cache_a_declared_script_input_changed_with_its_time_reruns_the_script() {
    let case = flagged();
    let cache = cache_of(&case);
    let before = run(&case, "warm", Some(&cache));
    fs::write(case.root.join("flag.txt"), "on\n").unwrap();
    let cached = run(&case, "cached", Some(&cache));
    assert!(
        !notes(&cached.log)
            .iter()
            .any(|note| matches!(note, Note::Refused(..))),
        "{}",
        cached.log
    );
    let counts = counted(&cached.log);
    assert_eq!(checks_of(&counts), [0, 1, 2, 3], "{}", cached.log);
    assert!(counts[0].2 >= 1, "{}", cached.log);
    let plain = run(&case, "plain", None);
    assert_same(&plain, &cached);
    assert!(!has_row(&before, "src/extra.rs"));
    assert_eq!(cached.file("src/extra.rs")["targets"], json!([LIB]));
}

#[test]
fn build_cache_a_cache_where_cargo_fails_does_not_reach_the_output() {
    let case = project(STABLE, LIB_ONLY);
    let cache = cache_of(&case);
    run(&case, "warm", Some(&cache));
    let checks = entry(&cache).join(current(&cache)).join("work/checks");
    set_writable(&checks, false);
    let cached = run(&case, "cached", Some(&cache));
    set_writable(&checks, true);
    assert!(
        cached
            .log
            .contains("gosanja-adapter-rust: build check 0 failed in the cache; the checks run again without it"),
        "{}",
        cached.log
    );
    let layers = cached.layers();
    assert_eq!(layers["base"]["status"], "ok");
    assert_eq!(layers["build"]["status"], "ok");
    let plain = run(&case, "plain", None);
    assert_same(&plain, &cached);
}

#[test]
fn build_cache_an_ordinary_edit_keeps_the_cache() {
    let case = project(STABLE, LIB_ONLY);
    let cache = cache_of(&case);
    run(&case, "warm", Some(&cache));
    fs::write(
        case.root.join("src/lib.rs"),
        "pub fn kept() {}\npub fn more() {}\n",
    )
    .unwrap();
    let cached = run(&case, "cached", Some(&cache));
    assert_reused(&cached);
    let counts = counted(&cached.log);
    assert!(counts[0].2 >= 1, "{}", cached.log);
    let plain = run(&case, "plain", None);
    assert_same(&plain, &cached);
}

#[test]
fn build_cache_a_unit_rebuilt_early_is_taken_fresh_later_in_the_run() {
    let case = project(STABLE, LIB_ONLY);
    let cache = cache_of(&case);
    run(&case, "warm", Some(&cache));
    fs::write(
        case.root.join("src/lib.rs"),
        "pub fn kept() {}\npub fn more() {}\n",
    )
    .unwrap();
    let cached = run(&case, "cached", Some(&cache));
    assert_reused(&cached);
    let counts = counted(&cached.log);
    assert!(counts[0].2 >= 1, "{}", cached.log);
    assert_eq!(counts[3].2, 0, "{}", cached.log);
    let plain = run(&case, "plain", None);
    assert_same(&plain, &cached);
}

/// After a refusal the run leaves the state of a new generation only, and the next run
/// reuses that one.
#[track_caller]
fn assert_starts_clean(case: &Case, cache: &Path, old: &str, refusing: &Published) {
    let new = current(cache);
    assert_ne!(new, old);
    assert_eq!(state(cache).unwrap()["generation"], new.as_str());
    let plain = run(case, "plain", None);
    assert_same(&plain, refusing);
    let next = run(case, "next", Some(cache));
    assert_reused(&next);
    assert_same(&plain, &next);
    assert_eq!(current(cache), new);
    assert!(!entry(cache).join(old).exists());
}

#[test]
fn build_cache_a_refusal_at_the_first_check_leaves_no_state() {
    let case = project(STABLE, LIB_ONLY);
    let cache = cache_of(&case);
    run(&case, "warm", Some(&cache));
    let old = current(&cache);
    assert_eq!(state(&cache).unwrap()["generation"], old.as_str());
    add_module_keeping_time(&case);
    let cached = run(&case, "cached", Some(&cache));
    let (check, _, after) = refused(&cached);
    assert_eq!(check, 0, "{}", cached.log);
    assert_eq!(checks_of(&after), [0, 1, 2, 3], "{}", cached.log);
    assert_starts_clean(&case, &cache, &old, &cached);
}

#[test]
fn build_cache_a_refusal_at_a_later_check_restarts_from_the_first() {
    let case = project(
        STABLE,
        &[
            (
                "src/lib.rs",
                "#[cfg(feature = \"extra\")]\nmod extra;\npub fn kept() {}\n",
            ),
            ("src/extra.rs", "pub fn extra() {}\n"),
        ],
    );
    fs::write(
        case.root.join("Cargo.toml"),
        "[package]\nname = 'probe'\nversion = '0.1.0'\nedition = '2021'\n\n[features]\nextra = []\n",
    )
    .unwrap();
    let cache = cache_of(&case);
    run(&case, "warm", Some(&cache));
    let old = current(&cache);
    assert_eq!(state(&cache).unwrap()["generation"], old.as_str());
    write_keeping_time(
        &case.root.join("src/extra.rs"),
        "pub fn extra() {}\npub fn more() {}\n",
    );
    let cached = run(&case, "cached", Some(&cache));
    let (check, reason, after) = refused(&cached);
    assert_eq!(check, 2, "{}", cached.log);
    assert!(changed_reported_fresh(&reason) >= 1, "{reason}");
    assert_eq!(checks_of(&after), [0, 1, 2, 3], "{}", cached.log);
    assert_starts_clean(&case, &cache, &old, &cached);
}

#[test]
fn build_cache_a_path_package_in_cargos_home_is_hashed() {
    let case = project(STABLE, &[("src/lib.rs", "pub fn kept() { dep::d() }\n")]);
    let dep = case.temp.path().join("cargo-home/dep");
    fs::create_dir_all(dep.join("src")).unwrap();
    fs::write(
        dep.join("Cargo.toml"),
        "[package]\nname = 'dep'\nversion = '0.1.0'\nedition = '2021'\n",
    )
    .unwrap();
    fs::write(dep.join("src/lib.rs"), "pub fn d() {}\n").unwrap();
    fs::write(
        case.root.join("Cargo.toml"),
        format!(
            "[package]\nname = 'probe'\nversion = '0.1.0'\nedition = '2021'\n\n[dependencies]\ndep = {{ path = '{}' }}\n",
            dep.display()
        ),
    )
    .unwrap();
    ok(&case
        .command(&case.bin.join("cargo"))
        .current_dir(&case.root)
        .args(["generate-lockfile", "--offline"])
        .output()
        .unwrap());
    let cache = cache_of(&case);
    run(&case, "warm", Some(&cache));
    write_keeping_time(&dep.join("src/lib.rs"), "pub fn d() {}\npub fn e() {}\n");
    let (messages, _) = check_in_a_copy(&case, &cache);
    assert!(
        messages.iter().any(|m| m["reason"] == "compiler-artifact"
            && m["target"]["name"] == "dep"
            && m["fresh"] == true),
        "Cargo itself finds the dependency fresh"
    );
    let cached = run(&case, "cached", Some(&cache));
    let (check, reason, _) = refused(&cached);
    assert_eq!(check, 0, "{}", cached.log);
    assert!(changed_reported_fresh(&reason) >= 1, "{reason}");
    assert!(reason.contains("/dep-"), "{reason}");
    let plain = run(&case, "plain", None);
    assert_same(&plain, &cached);
}

#[test]
fn build_cache_an_empty_directory_under_a_declared_directory_is_seen() {
    let case = project(
        r#"fn main() {
    println!("cargo::rerun-if-changed=probe-dir");
    println!("cargo::rustc-check-cfg=cfg(sub_present)");
    if std::path::Path::new("probe-dir/sub").is_dir() {
        println!("cargo::rustc-cfg=sub_present");
    }
}
"#,
        &[
            (
                "src/lib.rs",
                "#[cfg(sub_present)]\nmod extra;\npub fn kept() {}\n",
            ),
            ("src/extra.rs", "pub fn extra() {}\n"),
        ],
    );
    let declared = case.root.join("probe-dir");
    fs::create_dir(&declared).unwrap();
    let earlier = time_of(&declared);
    let cache = cache_of(&case);
    let before = run(&case, "warm", Some(&cache));
    fs::create_dir(declared.join("sub")).unwrap();
    set_time(&declared.join("sub"), earlier);
    set_time(&declared, earlier);
    let (_, log) = check_in_a_copy(&case, &cache);
    assert!(
        !log.lines()
            .any(|line| line.contains("Running `") && line.contains("build-script-build`")),
        "Cargo itself finds the script fresh\n{log}"
    );
    let cached = run(&case, "cached", Some(&cache));
    let (check, reason, _) = refused(&cached);
    assert_eq!(check, 0, "{}", cached.log);
    assert!(
        reason.contains("the build script of path+file://"),
        "{reason}"
    );
    let plain = run(&case, "plain", None);
    assert_same(&plain, &cached);
    assert!(!has_row(&before, "src/extra.rs"));
    assert_eq!(cached.file("src/extra.rs")["targets"], json!([LIB]));
}

#[test]
fn build_cache_a_path_the_compilers_files_cannot_carry_is_ignored() {
    let case = project(STABLE, LIB_ONLY);
    let cache = case.temp.path().join("build:cache");
    fs::create_dir(&cache).unwrap();
    let cached = run(&case, "cached", Some(&cache));
    assert!(
        cached.log.lines().any(|line| line
            .starts_with("gosanja-adapter-rust: build cache ignored: ")
            && line.contains("':'")),
        "{}",
        cached.log
    );
    assert!(notes(&cached.log).is_empty(), "{}", cached.log);
    assert_eq!(fs::read_dir(&cache).unwrap().count(), 0);
    let plain = run(&case, "plain", None);
    assert_same(&plain, &cached);
}

#[test]
fn build_cache_an_unusable_value_given_by_hand_is_ignored() {
    let case = project(STABLE, LIB_ONLY);
    let plain = run(&case, "plain", None);
    for (name, value, place) in [
        (
            "relative",
            PathBuf::from("relative-cache"),
            case.temp.path().join("relative-cache"),
        ),
        ("in-root", case.root.join("cache"), case.root.join("cache")),
        (
            "in-out",
            case.temp.path().join("in-out/cache"),
            case.temp.path().join("in-out/cache"),
        ),
    ] {
        let cached = run(&case, name, Some(&value));
        let layers = cached.layers();
        assert_eq!(layers["base"]["status"], "ok", "{name}");
        assert_eq!(layers["build"]["status"], "ok", "{name}");
        assert!(
            cached
                .log
                .contains("gosanja-adapter-rust: build cache ignored: "),
            "{name}: {}",
            cached.log
        );
        assert!(!place.exists(), "{name}");
        assert_same(&plain, &cached);
    }
}

#[test]
fn build_cache_the_engine_passes_the_cache_and_a_warm_cache_publishes_the_same_snapshot() {
    let case = project(STABLE, LIB_ONLY);
    symlink(
        support::adapter_binary(),
        case.bin.join("gosanja-adapter-rust"),
    )
    .expect("install the adapter");
    let cache = case.temp.path().join("engine-cache");
    let snapshot = |name: &str, cache: Option<&Path>| {
        let out = case.temp.path().join(name);
        let mut command = index_command(&case, &case.root, &out);
        command.args(["--layers", LAYERS]);
        if let Some(cache) = cache {
            command.arg("--cache").arg(cache);
        }
        let output = command.output().expect("gosanja runs");
        ok(&output);
        (
            snapshot_bytes(&out),
            String::from_utf8(output.stderr).unwrap(),
        )
    };
    let (cold, _) = snapshot("cold", Some(&cache));
    let (warm, log) = snapshot("warm", Some(&cache));
    let (plain, _) = snapshot("plain", None);
    assert_eq!(cold, plain);
    assert_eq!(warm, plain);
    let counts = counted(&log);
    assert_eq!(checks_of(&counts), [0, 1, 2, 3], "{log}");
    assert!(counts[0].1 > 0, "{log}");
    assert!(cache.join("rust").is_dir());
}

#[test]
fn build_cache_a_later_check_that_starts_failing_restarts_from_the_first() {
    let case = project(
        STABLE,
        &[
            (
                "src/lib.rs",
                "#[cfg(feature = \"extra\")]\nmod extra;\npub fn kept() {}\n",
            ),
            ("src/extra.rs", "pub fn extra() {}\n"),
        ],
    );
    fs::write(
        case.root.join("Cargo.toml"),
        "[package]\nname = 'probe'\nversion = '0.1.0'\nedition = '2021'\n\n[features]\nextra = []\n",
    )
    .unwrap();
    let cache = cache_of(&case);
    run(&case, "warm", Some(&cache));
    assert!(state(&cache).is_some());
    fs::write(
        case.root.join("src/extra.rs"),
        "pub fn extra() -> u8 { \"\" }\n",
    )
    .unwrap();
    let cached = run(&case, "cached", Some(&cache));
    let (check, reason, after) = refused(&cached);
    assert_eq!(
        (check, reason.as_str()),
        (2, "the check did not succeed"),
        "{}",
        cached.log
    );
    // In the new generation the run is one without the cache: check 2 fails there too and,
    // as in any run, it and check 3 run again in directories of their own.
    assert_eq!(checks_of(&after), [0, 1], "{}", cached.log);
    assert!(
        cached
            .log
            .contains("build check 2 runs again in directories of its own"),
        "{}",
        cached.log
    );
    assert!(state(&cache).is_none(), "{}", cached.log);
    let plain = run(&case, "plain", None);
    assert_same(&plain, &cached);
}

#[test]
fn build_cache_a_script_result_older_than_the_run_without_a_record_is_refused() {
    let case = project(STABLE, LIB_ONLY);
    let cache = cache_of(&case);
    let plain = run(&case, "plain", None);
    run(&case, "warm", Some(&cache));
    let mut recorded = state(&cache).unwrap();
    assert_ne!(recorded["scripts"], json!([]));
    recorded["scripts"] = json!([]);
    fs::write(
        entry(&cache).join("state.json"),
        serde_json::to_vec(&recorded).unwrap(),
    )
    .unwrap();
    let cached = run(&case, "cached", Some(&cache));
    let (check, _, after) = refused(&cached);
    assert_eq!(check, 0, "{}", cached.log);
    assert_eq!(checks_of(&after), [0, 1, 2, 3], "{}", cached.log);
    assert_same(&plain, &cached);
}
