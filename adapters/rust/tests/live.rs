//! The adapter as installed, in the caller's own environment, with rustup and whatever the
//! caller has configured. Every test here is ignored in the gate and run by
//! `scripts/check-live.sh`. Build and output directories lie under `/var/tmp`; the workspaces
//! are written by the tests.
#![cfg(unix)]

#[expect(dead_code, reason = "these runs use part of the shared harness")]
mod support;

#[path = "live/write_isolation.rs"]
mod write_isolation;

#[path = "live/dependency_origins.rs"]
mod dependency_origins;

#[path = "live/public_corpus.rs"]
mod public_corpus;

#[path = "live/compiler_views.rs"]
mod compiler_views;

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use support::{engine, listing, shipped_binary};

fn scratch() -> tempfile::TempDir {
    tempfile::tempdir_in("/var/tmp").expect("a directory under /var/tmp")
}

fn write(root: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("a parent")).expect("mkdir");
        fs::write(path, text).expect("write");
    }
}

/// Writes `Cargo.lock` without touching anything else of the tree.
fn lock(root: &Path) {
    let status = Command::new("cargo")
        .args(["generate-lockfile", "--offline"])
        .current_dir(root)
        .status()
        .expect("cargo runs");
    assert!(
        status.success(),
        "cargo generate-lockfile in {}",
        root.display()
    );
}

fn read_only(root: &Path, on: bool) {
    for entry in walk(root) {
        let meta = fs::symlink_metadata(&entry).expect("stat");
        if meta.file_type().is_symlink() {
            continue;
        }
        let mode = match (meta.is_dir(), on) {
            (true, true) => 0o555,
            (true, false) => 0o755,
            (false, true) => 0o444,
            (false, false) => 0o644,
        };
        fs::set_permissions(&entry, fs::Permissions::from_mode(mode)).expect("chmod");
    }
}

fn walk(root: &Path) -> Vec<PathBuf> {
    let mut out = vec![root.to_owned()];
    let mut i = 0;
    while i < out.len() {
        let path = out[i].clone();
        if fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir()) {
            let mut children: Vec<_> = fs::read_dir(&path)
                .expect("readable")
                .map(|e| e.expect("an entry").path())
                .collect();
            children.sort();
            out.extend(children);
        }
        i += 1;
    }
    out
}

/// What differs between two listings: entries added, removed or changed.
fn difference(
    before: &BTreeMap<PathBuf, (u32, Vec<u8>)>,
    after: &BTreeMap<PathBuf, (u32, Vec<u8>)>,
) -> Vec<PathBuf> {
    let mut paths: Vec<_> = before
        .keys()
        .chain(after.keys())
        .filter(|p| before.get(*p) != after.get(*p))
        .cloned()
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

/// Runs the adapter on `root` into a fresh output directory; the result and the output.
fn adapter(root: &Path, env: &[(&str, &OsStr)]) -> (Value, tempfile::TempDir) {
    let out = scratch();
    let mut command = Command::new(shipped_binary());
    command
        .arg("index")
        .arg("--root")
        .arg(root)
        .arg("--out")
        .arg(out.path());
    for (key, value) in env {
        command.env(key, value);
    }
    let output = command.output().expect("the adapter runs");
    assert!(
        output.status.success(),
        "exit {:?}\n{}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    let result: Value =
        serde_json::from_slice(&fs::read(out.path().join("result.json")).expect("result.json"))
            .expect("JSON");
    if result["layers"]["base"]["status"] != "ok" {
        eprintln!("{}", String::from_utf8_lossy(&output.stderr));
    }
    (result, out)
}

/// Runs `gosanja index` with the adapter on `root`; the snapshot directory. The Cargo home
/// is made for the run and holds no configuration, as for the goldens, so that flags in the
/// contributor's own Cargo home cannot decide the calls layer; the projects run here have
/// path dependencies only.
fn snapshot(root: &Path, cache: &Path) -> PathBuf {
    snapshot_with_options(root, cache, &[])
}

fn snapshot_with_options(root: &Path, cache: &Path, options: &[&str]) -> PathBuf {
    let out = cache.join("snapshot");
    let output = Command::new(engine())
        .arg("index")
        .args(options)
        .arg("--adapter")
        .arg(shipped_binary())
        .arg("--root")
        .arg(root)
        .arg("--out")
        .arg(&out)
        .env("XDG_CACHE_HOME", cache.join("cache"))
        .env("CARGO_HOME", cache.join("cargo-home"))
        .output()
        .expect("gosanja runs");
    assert!(
        output.status.success(),
        "exit {:?}\n{}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    out
}

fn base(result: &Value) -> &Value {
    &result["layers"]["base"]
}

fn table(dir: &Path, name: &str) -> Vec<Value> {
    fs::read_to_string(dir.join(name))
        .expect("a table")
        .lines()
        .map(|l| serde_json::from_str(l).expect("JSON"))
        .collect()
}

/// A locked library without project code.
fn plain_workspace(root: &Path, config: Option<&str>) {
    write(
        root,
        &[
            (
                "Cargo.toml",
                "[workspace]\n\n[package]\nname = \"plain\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
            ),
            ("src/lib.rs", "pub fn f() -> u8 { 1 }\n"),
        ],
    );
    if let Some(config) = config {
        write(root, &[(".cargo/config.toml", config)]);
    }
    lock(root);
}
