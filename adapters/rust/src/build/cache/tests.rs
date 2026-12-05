use super::fingerprint::Inputs;
use super::identity::{config, environment};
use super::*;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::process::{Command, Stdio};
use std::sync::{PoisonError, RwLock, RwLockReadGuard};
use std::time::{Duration, Instant};

/// A process being started holds a copy of every descriptor open at that moment until it runs
/// its program, and with it every lock taken through one; the cases that release a lock and
/// take it again keep a process from being started meanwhile.
static STARTING: RwLock<()> = RwLock::new(());

struct Place {
    _starting: Option<RwLockReadGuard<'static, ()>>,
    _temp: tempfile::TempDir,
    root: PathBuf,
    out: PathBuf,
    cache: PathBuf,
}

fn place() -> Place {
    Place {
        _starting: Some(STARTING.read().unwrap_or_else(PoisonError::into_inner)),
        ..place_starting_processes()
    }
}

fn place_starting_processes() -> Place {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().canonicalize().unwrap();
    let root = base.join("root");
    let out = base.join("out");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&out).unwrap();
    Place {
        _starting: None,
        _temp: temp,
        root,
        out,
        cache: base.join("cache"),
    }
}

impl Place {
    fn identity(&self) -> Identity {
        Identity {
            format: FORMAT,
            adapter: "adapter".into(),
            root: self.root.clone(),
            lock: "lock".into(),
            compiler: "/toolchain/bin/rustc".into(),
            version: "rustc 1.0.0".into(),
            cargo: "cargo 1.0.0".into(),
            config: "config".into(),
            environment: "environment".into(),
        }
    }

    fn open_once(&self, identity: &Identity) -> Option<Cache> {
        Cache::open(&self.cache, &self.root, &self.out, || Ok(identity.clone()))
    }

    /// Open the cache, retrying while its lock still reads as held for a moment after this
    /// test released it, which happens now and then when the whole library's tests run
    /// together.
    fn open(&self, identity: &Identity) -> Option<Cache> {
        retrying(|| self.open_once(identity))
    }

    /// The generation of a cache in which a run with `identity` ended cleanly.
    fn saved(&self, identity: &Identity) -> String {
        let cache = self.open(identity).unwrap();
        cache
            .save(Known::new(), Scripts::default(), &mut Hashes::default())
            .unwrap();
        cache.generation.clone()
    }

    /// The root's entry, beside its lock file.
    fn entry(&self) -> PathBuf {
        let mut dirs: Vec<_> = fs::read_dir(&self.cache)
            .unwrap()
            .map(|item| item.unwrap().path())
            .filter(|path| path.is_dir())
            .collect();
        assert_eq!(dirs.len(), 1, "{dirs:?}");
        dirs.pop().unwrap()
    }
}

/// `open` again while it gives nothing, for up to five seconds.
fn retrying(mut open: impl FnMut() -> Option<Cache>) -> Option<Cache> {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let cache = open();
        if cache.is_some() || Instant::now() > until {
            return cache;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[track_caller]
fn new_generation(place: &Place, old: &str, cache: Option<Cache>, reason: &str) {
    let mut cache = cache.expect("the cache is used");
    assert_ne!(cache.generation, old);
    assert!(cache.take_reuse().is_none());
    assert_eq!(cache.started_empty.as_deref(), Some(reason));
    assert_eq!(
        fs::read_to_string(place.entry().join(CURRENT)).unwrap(),
        cache.generation
    );
    assert!(place.entry().join(&cache.generation).is_dir());
}

#[track_caller]
fn a_difference_in(change: impl FnOnce(&mut Identity), reason: &str) {
    let place = place();
    let recorded = place.identity();
    let old = place.saved(&recorded);
    let mut now = recorded;
    change(&mut now);
    new_generation(&place, &old, place.open(&now), reason);
}

#[test]
fn build_cache_a_matching_state_is_reused_and_removed() {
    let place = place();
    let identity = place.identity();
    let old = place.saved(&identity);
    let mut cache = place.open(&identity).unwrap();
    assert_eq!(cache.generation, old);
    assert!(cache.take_reuse().is_some());
    assert!(cache.started_empty.is_none());
    assert!(!place.entry().join(STATE).exists());
    assert!(cache.work().starts_with(place.entry().join(&old)));
}

#[test]
fn build_cache_a_different_adapter_starts_a_new_generation() {
    a_difference_in(|i| i.adapter = "other".into(), "the adapter differs");
}

#[test]
fn build_cache_a_different_root_starts_a_new_generation() {
    a_difference_in(|i| i.root = "/other".into(), "the project root differs");
}

#[test]
fn build_cache_a_different_lock_starts_a_new_generation() {
    a_difference_in(|i| i.lock = "other".into(), "Cargo.lock differs");
}

#[test]
fn build_cache_a_different_compiler_path_starts_a_new_generation() {
    a_difference_in(
        |i| i.compiler = "/other/bin/rustc".into(),
        "the compiler's path differs",
    );
}

#[test]
fn build_cache_a_different_compiler_starts_a_new_generation() {
    a_difference_in(|i| i.version = "rustc 2.0.0".into(), "the compiler differs");
}

#[test]
fn build_cache_a_different_cargo_starts_a_new_generation() {
    a_difference_in(|i| i.cargo = "cargo 2.0.0".into(), "Cargo differs");
}

#[test]
fn build_cache_a_different_configuration_starts_a_new_generation() {
    a_difference_in(
        |i| i.config = "other".into(),
        "Cargo's configuration differs",
    );
}

#[test]
fn build_cache_a_different_environment_starts_a_new_generation() {
    a_difference_in(
        |i| i.environment = "other".into(),
        "the environment differs",
    );
}

#[test]
fn build_cache_another_format_starts_a_new_generation() {
    let place = place();
    let identity = place.identity();
    let old = place.saved(&identity);
    let path = place.entry().join(STATE);
    let mut state: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    state["format"] = (FORMAT + 1).into();
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    new_generation(
        &place,
        &old,
        place.open(&identity),
        "its state is of another format",
    );
}

#[test]
fn build_cache_a_state_of_another_generation_starts_a_new_one() {
    let place = place();
    let identity = place.identity();
    let old = place.saved(&identity);
    let entry = place.entry();
    fs::create_dir(entry.join("g-9-0-0")).unwrap();
    fs::write(entry.join(CURRENT), "g-9-0-0").unwrap();
    new_generation(
        &place,
        &old,
        place.open(&identity),
        "its state is of another generation",
    );
}

#[test]
fn build_cache_a_missing_state_starts_a_new_generation() {
    let place = place();
    let identity = place.identity();
    let old = place.saved(&identity);
    fs::remove_file(place.entry().join(STATE)).unwrap();
    new_generation(&place, &old, place.open(&identity), "it holds no state");
}

#[test]
fn build_cache_an_unreadable_state_starts_a_new_generation() {
    let place = place();
    let identity = place.identity();
    let old = place.saved(&identity);
    fs::write(place.entry().join(STATE), "{").unwrap();
    let mut cache = place.open(&identity).unwrap();
    assert_ne!(cache.generation, old);
    assert!(cache.take_reuse().is_none());
    assert!(
        cache
            .started_empty
            .as_deref()
            .is_some_and(|reason| reason.starts_with("its state cannot be read: ")),
        "{:?}",
        cache.started_empty
    );
}

#[test]
fn build_cache_a_state_that_cannot_be_removed_starts_a_new_generation() {
    let place = place();
    let identity = place.identity();
    let old = place.saved(&identity);
    let cache = retrying(|| {
        Cache::open_with(
            &place.cache,
            &place.root,
            &place.out,
            || Ok(identity.clone()),
            |_| Err(io::Error::other("refused")),
        )
    });
    new_generation(&place, &old, cache, "its state cannot be removed: refused");
}

#[test]
fn build_cache_the_environment_leaves_out_what_the_output_decides() {
    let vars = |pairs: &[(&str, &str)]| -> BTreeMap<OsString, OsString> {
        pairs
            .iter()
            .map(|(name, value)| (OsString::from(name), OsString::from(value)))
            .collect()
    };
    let base = environment(&vars(&[("PATH", "/bin"), ("TMPDIR", "/out-1/work/tmp")]));
    assert_eq!(
        environment(&vars(&[("PATH", "/bin"), ("TMPDIR", "/out-2/work/tmp")])),
        base
    );
    assert_ne!(
        environment(&vars(&[
            ("PATH", "/usr/bin"),
            ("TMPDIR", "/out-1/work/tmp")
        ])),
        base
    );
}

#[test]
fn build_cache_a_busy_cache_is_not_waited_for() {
    let place = place();
    let identity = place.identity();
    let held = place.open(&identity).unwrap();
    let started = Instant::now();
    assert!(place.open_once(&identity).is_none());
    assert!(started.elapsed() < Duration::from_secs(2));
    drop(held);
    assert!(place.open(&identity).is_some());
}

#[test]
fn build_cache_a_crashed_runs_writer_stays_out_of_the_next_generation() {
    let place = place_starting_processes();
    let identity = place.identity();
    place.saved(&identity);
    // A run takes the generation again, which removes its state, and stops without ending
    // cleanly; a compiler it started goes on writing by its own paths.
    let crashed = place.open(&identity).unwrap();
    let target = crashed.work().join("checks/target");
    drop(crashed);
    let starting = STARTING.write().unwrap_or_else(PoisonError::into_inner);
    let mut writer = Command::new("sh")
        .args([
            "-c",
            r#"i=0; while :; do mkdir -p "$1" && : > "$1/f$i"; i=$((i+1)); sleep 0.01; done"#,
            "sh",
        ])
        .arg(&target)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    drop(starting);
    std::thread::sleep(Duration::from_millis(100));
    let next = place.open(&identity).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let written = target.is_dir() && fs::read_dir(&target).unwrap().count() > 0;
    let generation = place.entry().join(&next.generation);
    let inside: Vec<_> = fs::read_dir(&generation)
        .unwrap()
        .map(|item| item.unwrap().path())
        .collect();
    writer.kill().unwrap();
    writer.wait().unwrap();
    assert_eq!(next.started_empty.as_deref(), Some("it holds no state"));
    assert!(written, "the writer went on writing");
    assert!(inside.is_empty(), "{inside:?}");
    assert!(!target.starts_with(&generation));
}

#[test]
fn build_cache_a_directory_another_user_can_write_is_ignored() {
    use std::os::unix::fs::PermissionsExt as _;
    let place = place();
    fs::create_dir_all(&place.cache).unwrap();
    fs::set_permissions(&place.cache, fs::Permissions::from_mode(0o777)).unwrap();
    assert!(place.open_once(&place.identity()).is_none());
    fs::set_permissions(&place.cache, fs::Permissions::from_mode(0o775)).unwrap();
    assert!(
        place.open(&place.identity()).is_some(),
        "the user's own group may write"
    );
}

#[test]
fn build_cache_a_current_generation_outside_the_entry_is_not_used() {
    let place = place();
    let identity = place.identity();
    let old = place.saved(&identity);
    let entry = place.entry();
    fs::create_dir(entry.join("../outside")).unwrap();
    let mut state: Value = serde_json::from_slice(&fs::read(entry.join(STATE)).unwrap()).unwrap();
    state["generation"] = "../outside".into();
    fs::write(entry.join(STATE), serde_json::to_vec(&state).unwrap()).unwrap();
    fs::write(entry.join(CURRENT), "../outside").unwrap();
    let cache = place.open(&identity);
    fs::remove_dir(entry.join("../outside")).unwrap();
    new_generation(&place, &old, cache, "it names no current generation");
}

#[test]
fn build_cache_configuration_in_an_ancestor_and_its_includes_counts() {
    let place = place();
    let before = config(&place.root, None);
    let dir = place.root.parent().unwrap().join(".cargo");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("config.toml"), "include = ['extra.toml']\n").unwrap();
    let with_ancestor = config(&place.root, None);
    assert_ne!(before, with_ancestor);
    fs::write(dir.join("extra.toml"), "[build]\njobs = 1\n").unwrap();
    let with_include = config(&place.root, None);
    assert_ne!(with_ancestor, with_include);
    for (include, file) in [
        ("include = 'one.toml'\n", "one.toml"),
        ("include = [{ path = 'two.toml' }]\n", "two.toml"),
    ] {
        fs::write(dir.join("config.toml"), include).unwrap();
        let before = config(&place.root, None);
        fs::write(dir.join(file), "[build]\njobs = 2\n").unwrap();
        assert_ne!(before, config(&place.root, None), "{include}");
    }
}

#[test]
fn build_cache_both_spellings_of_a_declared_input_count() {
    let place = place();
    fs::write(place.root.join("a.txt"), "a").unwrap();
    fs::write(place.root.join("b.txt"), "b").unwrap();
    let inputs = Inputs::of(
        b"cargo:rerun-if-changed=a.txt\ncargo::rerun-if-changed=b.txt\n",
        Some(&place.root),
        false,
    )
    .unwrap();
    assert_eq!(
        inputs.paths,
        [place.root.join("a.txt"), place.root.join("b.txt")]
    );
    assert!(!inputs.package);
}

#[test]
fn build_cache_a_declared_input_counts_by_permission_presence_and_entries() {
    use std::os::unix::fs::PermissionsExt as _;
    let place = place();
    let file = place.root.join("input.txt");
    fs::write(&file, "same").unwrap();
    let inputs = Inputs::of(
        b"cargo::rerun-if-changed=input.txt\n",
        Some(&place.root),
        false,
    )
    .unwrap();
    assert!(inputs.unchanged());
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!inputs.unchanged(), "a permission change counts");
    let absent = Inputs::of(
        b"cargo::rerun-if-changed=later.txt\n",
        Some(&place.root),
        false,
    )
    .unwrap();
    assert!(absent.unchanged());
    fs::write(place.root.join("later.txt"), "").unwrap();
    assert!(!absent.unchanged(), "a declared file that appears counts");
}

#[test]
fn build_cache_a_package_directory_leaves_out_git_and_build_directories() {
    let place = place();
    fs::write(place.root.join("lib.rs"), "").unwrap();
    for dir in [".git", "target"] {
        fs::create_dir(place.root.join(dir)).unwrap();
    }
    fs::write(place.root.join("target/CACHEDIR.TAG"), "").unwrap();
    let inputs = Inputs::of(b"", Some(&place.root), false).unwrap();
    assert!(inputs.package);
    fs::write(place.root.join(".git/index"), "x").unwrap();
    fs::write(place.root.join("target/out"), "x").unwrap();
    assert!(inputs.unchanged());
    fs::create_dir(place.root.join("other")).unwrap();
    fs::write(place.root.join("other/out"), "x").unwrap();
    assert!(!inputs.unchanged(), "any other directory counts");
}

#[test]
fn build_cache_only_registry_and_git_sources_are_fixed() {
    let place = place();
    let meta = serde_json::json!({ "packages": [
        { "id": "reg", "manifest_path": place.root.join("reg/Cargo.toml"),
          "source": "registry+https://github.com/rust-lang/crates.io-index" },
        { "id": "sparse", "manifest_path": place.root.join("sparse/Cargo.toml"),
          "source": "sparse+https://index.crates.io/" },
        { "id": "git", "manifest_path": place.root.join("git/Cargo.toml"),
          "source": "git+https://example.invalid/repo#0" },
        { "id": "path", "manifest_path": place.root.join("path/Cargo.toml"), "source": null },
    ]});
    let sources = Sources::new(&meta);
    for id in ["reg", "sparse", "git"] {
        assert_eq!(
            sources.fixed(id),
            Some(place.root.join(id).as_path()),
            "{id}"
        );
    }
    assert_eq!(sources.fixed("path"), None);
}

#[test]
fn build_cache_a_package_only_some_features_resolve_is_still_described() {
    let place = place();
    let sources = Sources::new(&serde_json::json!({ "packages": [] }));
    assert_eq!(
        sources.of("registry+https://github.com/rust-lang/crates.io-index#lzma@0.1.0"),
        Some((None, true))
    );
    let id = format!("path+file://{}#extra@0.1.0", place.root.display());
    assert_eq!(sources.of(&id), Some((Some(place.root.clone()), false)));
    assert_eq!(sources.of("path+file:///with%20space#extra@0.1.0"), None);
    let outside = place.out.join("system.h");
    fs::write(&outside, "x").unwrap();
    let printed = format!(
        "cargo:rerun-if-changed=build.rs\ncargo:rerun-if-changed={}\n",
        outside.display()
    );
    let inputs = Inputs::of(printed.as_bytes(), None, true).unwrap();
    assert_eq!(inputs.paths, std::slice::from_ref(&outside));
    fs::write(&outside, "y").unwrap();
    assert!(!inputs.unchanged());
}
