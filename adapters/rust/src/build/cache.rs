//! The checks' Cargo directories and what the checks recorded about them, kept between runs in
//! the directory the caller names in `GOSANJA_CACHE_DIR`.
//!
//! A root's entry holds generations of directories. A run uses the current generation again
//! only when everything that decides what Cargo builds is as the last clean run there recorded
//! it, and it compares content, not times: the files every recorded compiler invocation read
//! and the inputs every recorded build script declared. Anything else starts a new generation,
//! whose checks run exactly as they do in a scratch directory.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs::{self, File, TryLockError};
use std::io::{self, Read as _};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::scripts::{Scripts, Seen};
use super::units::{self, Invocation, Known};
use super::{Launch, NOTE, probe};

/// The version of `state.json`'s layout.
const FORMAT: u32 = 1;
const STATE: &str = "state.json";
const CURRENT: &str = "current";

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

/// Everything outside the recorded evidence that decides what the checks build. Only digests
/// are kept, since the environment can hold credentials of proxies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Identity {
    pub format: u32,
    /// The adapter's executable.
    pub adapter: String,
    pub root: PathBuf,
    /// `Cargo.lock`.
    pub lock: String,
    pub compiler: PathBuf,
    /// The compiler's `-vV`.
    pub version: String,
    /// `cargo -V`.
    pub cargo: String,
    /// Every Cargo configuration file read for the root, by name and content.
    pub config: String,
    /// The checks' environment, names and values.
    pub environment: String,
}

impl Identity {
    fn difference(&self, recorded: &Self) -> Option<&'static str> {
        [
            (
                self.format != recorded.format,
                "its state is of another format",
            ),
            (self.adapter != recorded.adapter, "the adapter differs"),
            (self.root != recorded.root, "the project root differs"),
            (self.lock != recorded.lock, "Cargo.lock differs"),
            (
                self.compiler != recorded.compiler,
                "the compiler's path differs",
            ),
            (self.version != recorded.version, "the compiler differs"),
            (self.cargo != recorded.cargo, "Cargo differs"),
            (
                self.config != recorded.config,
                "Cargo's configuration differs",
            ),
            (
                self.environment != recorded.environment,
                "the environment differs",
            ),
        ]
        .into_iter()
        .find_map(|(differs, reason)| differs.then_some(reason))
    }
}

/// The identity of a run of the checks over `root`.
///
/// # Errors
/// The reason, when a part cannot be established.
pub(super) fn identity(
    root: &Path,
    out: &Path,
    meta: &Value,
    compiler: &Path,
    version: &str,
    launch: &mut Launch<'_>,
) -> Result<Identity, String> {
    let adapter = std::env::current_exe()
        .and_then(fs::read)
        .map_err(|e| format!("the adapter's executable cannot be read: {e}"))?;
    let workspace = meta["workspace_root"]
        .as_str()
        .map_or_else(|| root.to_owned(), PathBuf::from);
    let lock = match fs::read(workspace.join("Cargo.lock")) {
        Ok(bytes) => hex(&Sha256::digest(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => "absent".into(),
        Err(e) => return Err(format!("Cargo.lock cannot be read: {e}")),
    };
    let cargo = probe(launch, "cargo", &["-V"]).ok_or("cargo -V did not answer")?;
    let project =
        crate::project::Project::new(root, out).map_err(|problem| problem.detail.clone())?;
    let vars = project.vars();
    Ok(Identity {
        format: FORMAT,
        adapter: hex(&Sha256::digest(adapter)),
        root: root.to_owned(),
        lock,
        compiler: compiler.to_owned(),
        version: version.to_owned(),
        cargo,
        config: config(root, vars.get(&OsString::from("CARGO_HOME")).map(Path::new)),
        environment: environment(vars),
    })
}

/// The project environment without what is derived from `--out` or names the checks'
/// directories, which differ between runs that may share a generation.
fn environment(vars: &BTreeMap<OsString, OsString>) -> String {
    let mut hasher = Sha256::new();
    for (name, value) in vars.iter().filter(|(name, _)| {
        !matches!(
            name.to_str(),
            Some("TMPDIR" | "TEMP" | "TMP" | "CARGO_TARGET_DIR" | "CARGO_BUILD_BUILD_DIR")
        )
    }) {
        for part in [name, value] {
            hasher.update(part.as_encoded_bytes());
            hasher.update([0]);
        }
    }
    hex(&hasher.finalize())
}

/// The configuration files Cargo reads for `root`: `.cargo/config.toml` and `.cargo/config`
/// in the root and each ancestor, those in Cargo's home, and the files their `include` keys
/// name. A file that is absent counts as absent.
fn config(root: &Path, home: Option<&Path>) -> String {
    let mut files: Vec<_> = root
        .ancestors()
        .flat_map(|dir| [dir.join(".cargo/config.toml"), dir.join(".cargo/config")])
        .collect();
    files.extend(
        home.into_iter()
            .flat_map(|home| [home.join("config.toml"), home.join("config")]),
    );
    let mut hasher = Sha256::new();
    let mut seen = BTreeSet::new();
    for file in files {
        config_file(&file, &mut hasher, &mut seen);
    }
    hex(&hasher.finalize())
}

fn config_file(path: &Path, hasher: &mut Sha256, seen: &mut BTreeSet<PathBuf>) {
    if !seen.insert(path.to_owned()) {
        return;
    }
    hasher.update(path.as_os_str().as_encoded_bytes());
    match fs::read(path) {
        Ok(bytes) => {
            hasher.update([1]);
            hasher.update((bytes.len() as u64).to_le_bytes());
            hasher.update(&bytes);
            let table = std::str::from_utf8(&bytes)
                .ok()
                .and_then(|text| text.parse::<toml::Table>().ok());
            let base = path.parent().unwrap_or(path);
            for include in table.as_ref().map(includes).unwrap_or_default() {
                config_file(&base.join(include), hasher, seen);
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => hasher.update([0]),
        Err(_) => hasher.update([2]),
    }
}

/// The paths an `include` key names: a string, or an array of strings and `{ path = … }`.
fn includes(table: &toml::Table) -> Vec<&str> {
    match table.get("include") {
        Some(toml::Value::String(path)) => vec![path],
        Some(toml::Value::Array(items)) => items
            .iter()
            .filter_map(|item| match item {
                toml::Value::String(path) => Some(path.as_str()),
                toml::Value::Table(entry) => entry.get("path")?.as_str(),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Where each package's sources lie, and whether they are a registry's or a git repository's
/// copy, which the lock fixes and Cargo does not compare by time.
#[derive(Debug, Default)]
pub(super) struct Sources(BTreeMap<String, (PathBuf, bool)>);

impl Sources {
    pub(super) fn new(meta: &Value) -> Self {
        Self(
            meta["packages"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|package| {
                    let id = package["id"].as_str()?;
                    let dir = Path::new(package["manifest_path"].as_str()?).parent()?;
                    let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_owned());
                    let fixed = package["source"].as_str().is_some_and(fixed_source);
                    Some((id.to_owned(), (dir, fixed)))
                })
                .collect(),
        )
    }

    /// Where the package `id` lies and whether its source is fixed. A package that Cargo
    /// resolves only with some features, as `--all-features` does, is not in the metadata;
    /// its id still says its source and, for a path package, its directory.
    fn of(&self, id: &str) -> Option<(Option<PathBuf>, bool)> {
        if let Some((dir, fixed)) = self.0.get(id) {
            return Some((Some(dir.clone()), *fixed));
        }
        if fixed_source(id) {
            return Some((None, true));
        }
        let dir = id.strip_prefix("path+file://")?.split_once('#')?.0;
        (!dir.contains('%')).then(|| (Some(PathBuf::from(dir)), false))
    }

    /// The directory a file of `package` is not hashed under, if any.
    fn fixed(&self, package: &str) -> Option<&Path> {
        self.0
            .get(package)
            .and_then(|(dir, fixed)| fixed.then_some(dir.as_path()))
    }
}

/// Whether a package source, or a package id, names a registry's or a git repository's copy.
fn fixed_source(source: &str) -> bool {
    ["registry+", "sparse+", "git+"]
        .iter()
        .any(|kind| source.starts_with(kind))
}

fn file_digest(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut chunk = [0; 1 << 13];
    loop {
        match file.read(&mut chunk).ok()? {
            0 => break,
            read => hasher.update(&chunk[..read]),
        }
    }
    Some(hex(&hasher.finalize()))
}

#[cfg(unix)]
fn mode(meta: &fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    meta.permissions().mode()
}

#[cfg(not(unix))]
fn mode(meta: &fs::Metadata) -> u32 {
    u32::from(meta.permissions().readonly())
}

/// What a build script declared it reads, as it is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Inputs {
    paths: Vec<PathBuf>,
    /// The script declared nothing, and `paths` is its package's directory.
    package: bool,
    digest: String,
}

impl Inputs {
    /// The inputs of a script of the package at `dir` that printed `printed`. Paths inside a
    /// fixed source are left out; without `dir`, a fixed package's relative declarations are
    /// taken to lie inside it.
    fn of(printed: &[u8], dir: Option<&Path>, fixed: bool) -> Option<Self> {
        let text = std::str::from_utf8(printed).ok()?;
        let declared: Vec<_> = text
            .lines()
            .filter_map(|line| {
                line.strip_prefix("cargo::rerun-if-changed=")
                    .or_else(|| line.strip_prefix("cargo:rerun-if-changed="))
            })
            .map(|path| dir.map_or_else(|| PathBuf::from(path), |dir| dir.join(path)))
            .collect();
        let package = declared.is_empty();
        let paths = if package {
            dir.map(Path::to_owned).into_iter().collect()
        } else {
            declared
        }
        .into_iter()
        .filter(|path| {
            !(fixed
                && dir.map_or(path.is_relative(), |dir| {
                    units::lexical(path).starts_with(dir)
                }))
        })
        .collect::<Vec<_>>();
        let digest = Self::digest(&paths, package)?;
        Some(Self {
            paths,
            package,
            digest,
        })
    }

    fn digest(paths: &[PathBuf], package: bool) -> Option<String> {
        let mut hasher = Sha256::new();
        for path in paths {
            hasher.update(path.as_os_str().as_encoded_bytes());
            hasher.update([0]);
            entry(path, fs::metadata(path), package, &mut hasher)?;
        }
        Some(hex(&hasher.finalize()))
    }

    fn unchanged(&self) -> bool {
        Self::digest(&self.paths, self.package).as_ref() == Some(&self.digest)
    }
}

/// One entry's type, permission bits and content; a directory's entries by name. Under a
/// package's directory, `.git` and directories holding a `CACHEDIR.TAG` are left out.
fn entry(
    path: &Path,
    meta: io::Result<fs::Metadata>,
    package: bool,
    hasher: &mut Sha256,
) -> Option<()> {
    let meta = match meta {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            hasher.update(b"absent\0");
            return Some(());
        }
        Err(_) => return None,
    };
    hasher.update(mode(&meta).to_le_bytes());
    if meta.is_symlink() {
        hasher.update(b"link\0");
        hasher.update(fs::read_link(path).ok()?.as_os_str().as_encoded_bytes());
        hasher.update([0]);
    } else if meta.is_dir() {
        hasher.update(b"dir\0");
        let mut entries = fs::read_dir(path)
            .ok()?
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        entries.sort_by_key(fs::DirEntry::file_name);
        for item in entries {
            let child = item.path();
            let meta = fs::symlink_metadata(&child);
            if package
                && (item.file_name() == ".git"
                    || meta.as_ref().is_ok_and(fs::Metadata::is_dir)
                        && child.join("CACHEDIR.TAG").exists())
            {
                continue;
            }
            hasher.update(item.file_name().as_encoded_bytes());
            hasher.update([0]);
            entry(&child, meta, package, hasher)?;
        }
        hasher.update(b"end\0");
    } else {
        hasher.update(b"file\0");
        hasher.update(file_digest(path)?.as_bytes());
    }
    Some(())
}

/// What a generation's units read, as the run that last observed each unit found it.
#[derive(Debug, Default)]
pub(super) struct Hashes {
    /// By dep-info file: every file the invocation's dep-info lists, outside fixed sources.
    files: BTreeMap<PathBuf, Option<BTreeMap<PathBuf, String>>>,
    /// By `OUT_DIR`.
    inputs: BTreeMap<PathBuf, Option<Inputs>>,
}

impl Hashes {
    /// Take the units and scripts a check reported as this run observed them. A unit no
    /// check reported keeps what was recorded for it.
    pub(super) fn observe(
        &mut self,
        run: &units::Run,
        scripts: Vec<(PathBuf, String)>,
        first: &BTreeMap<PathBuf, Seen>,
        sources: &Sources,
    ) {
        for depfile in &run.live {
            self.files.insert(depfile.clone(), None);
        }
        for unit in &run.units {
            let fixed = sources.fixed(&unit.package);
            let files = unit
                .files
                .iter()
                .filter(|listing| fixed.is_none_or(|dir| !listing.canonical.starts_with(dir)))
                .map(|listing| Some((listing.canonical.clone(), file_digest(&listing.canonical)?)))
                .collect();
            self.files.insert(unit.depfile.clone(), files);
        }
        for (out_dir, package) in scripts {
            let inputs = first.get(&out_dir).and_then(|seen| {
                let (dir, fixed) = sources.of(&package)?;
                if dir.is_none() && !fixed {
                    return None;
                }
                Inputs::of(seen.printed()?, dir.as_deref(), fixed)
            });
            self.inputs.insert(out_dir, inputs);
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct RecordedInvocation {
    depfile: PathBuf,
    invocation: Invocation,
    files: Option<BTreeMap<PathBuf, String>>,
}

#[derive(Debug, Serialize, Deserialize)]
struct RecordedScript {
    out_dir: PathBuf,
    seen: Seen,
    inputs: Option<Inputs>,
}

#[derive(Debug, Serialize, Deserialize)]
struct State {
    #[serde(flatten)]
    identity: Identity,
    generation: String,
    invocations: Vec<RecordedInvocation>,
    scripts: Vec<RecordedScript>,
}

/// What a run starts from in a generation an earlier run left.
#[derive(Default)]
pub(super) struct Reuse {
    pub known: Known,
    pub scripts: Scripts,
    /// The dep-info files of recorded invocations whose files now differ or cannot be read.
    pub changed: BTreeSet<PathBuf>,
    pub hashes: Hashes,
}

impl Reuse {
    fn load(state: State, started: SystemTime) -> Self {
        let mut reuse = Self::default();
        for recorded in state.invocations {
            let unchanged = recorded.files.as_ref().is_some_and(|files| {
                files
                    .iter()
                    .all(|(path, digest)| file_digest(path).as_ref() == Some(digest))
            });
            if !unchanged {
                reuse.changed.insert(recorded.depfile.clone());
            }
            reuse
                .hashes
                .files
                .insert(recorded.depfile.clone(), recorded.files);
            reuse.known.insert(recorded.depfile, recorded.invocation);
        }
        let mut first = BTreeMap::new();
        let mut changed = BTreeSet::new();
        for recorded in state.scripts {
            if !recorded.inputs.as_ref().is_some_and(Inputs::unchanged) {
                changed.insert(recorded.out_dir.clone());
            }
            reuse
                .hashes
                .inputs
                .insert(recorded.out_dir.clone(), recorded.inputs);
            first.insert(recorded.out_dir, recorded.seen);
        }
        reuse.scripts = Scripts::recorded(first, changed, started);
        reuse
    }
}

/// Whether only this user can write the cache directory `dir` and the directory that holds
/// it: Cargo runs build scripts and loads procedural macros it finds fresh there, so another
/// user who could write there could run code as this one. The owner is compared with that of
/// `lock`, which this run created or opened for writing, and a group may write only when it
/// is that file's group.
#[cfg(unix)]
fn private(dir: &Path, lock: &File) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt as _;
    let mine = lock.metadata().map_err(|e| e.to_string())?;
    for dir in [Some(dir), dir.parent()].into_iter().flatten() {
        let meta = fs::metadata(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        // The group this user's own files get may write; with user private groups that is
        // this user alone.
        let group = meta.mode() & 0o020 != 0 && meta.gid() != mine.gid();
        if meta.uid() != mine.uid() || meta.mode() & 0o002 != 0 || group {
            return Err(format!("{} can be written by another user", dir.display()));
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn private(_: &Path, _: &File) -> Result<(), String> {
    Ok(())
}

/// `path`, with links resolved as far as it exists.
fn resolve(path: &Path) -> Result<PathBuf, String> {
    if path
        .components()
        .any(|part| matches!(part, Component::CurDir | Component::ParentDir))
    {
        return Err("its path has a . or .. component".into());
    }
    let mut missing = Vec::new();
    let mut existing = path;
    loop {
        match existing.canonicalize() {
            Ok(base) => return Ok(missing.iter().rev().fold(base, |dir, part| dir.join(part))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let (Some(part), Some(parent)) = (existing.file_name(), existing.parent()) else {
                    return Err(format!("it cannot be resolved: {e}"));
                };
                missing.push(part);
                existing = parent;
            }
            Err(e) => return Err(format!("it cannot be resolved: {e}")),
        }
    }
}

/// A path the compiler's dep-info files carry unambiguously, since the checks' directories lie
/// under it.
fn carried(path: &Path) -> Result<(), String> {
    let text = path.to_str().ok_or("its path is not UTF-8")?;
    if text.contains(':') {
        return Err("its path holds ':', which a compiler's dependency file cannot carry".into());
    }
    if text.chars().any(char::is_control) {
        return Err(
            "its path holds a control character, which a compiler's dependency file cannot carry"
                .into(),
        );
    }
    Ok(())
}

/// The cache directory `value` names, resolved, when it can be used for `root`.
fn usable(value: &Path, root: &Path, out: &Path) -> Result<PathBuf, String> {
    if !value.is_absolute() {
        return Err("its path is not absolute".into());
    }
    carried(value)?;
    let dir = resolve(value)?;
    carried(&dir)?;
    if dir.starts_with(root) {
        return Err("it lies in the project root".into());
    }
    if dir.starts_with(out) {
        return Err("it lies in the output directory".into());
    }
    Ok(dir)
}

/// A new generation's directory, under a name no generation had, named current.
fn generation(entry: &Path) -> io::Result<String> {
    let mut n = fs::read_dir(entry)?
        .filter_map(Result::ok)
        .filter_map(|item| {
            let name = item.file_name().into_string().ok()?;
            name.strip_prefix("g-")?
                .split('-')
                .next()?
                .parse::<u64>()
                .ok()
        })
        .max()
        .map_or(0, |n| n + 1);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let name = loop {
        let name = format!("g-{n}-{}-{nanos}", std::process::id());
        match fs::create_dir(entry.join(&name)) {
            Ok(()) => break name,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e),
        }
    };
    replace(&entry.join(CURRENT), name.as_bytes())?;
    Ok(name)
}

/// Write `path` under a temporary name, then rename it into place.
fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(format!(".{}.tmp", std::process::id()));
    fs::write(&temporary, bytes)?;
    fs::rename(&temporary, path)
}

/// A root's entry in the cache, held for this run alone.
pub(super) struct Cache {
    /// The directory as the caller named it, for the notes.
    named: PathBuf,
    entry: PathBuf,
    _lock: File,
    identity: Identity,
    generation: String,
    reuse: Option<Reuse>,
    /// Why the run started a new generation, when it did.
    started_empty: Option<String>,
}

impl Cache {
    /// The cache `value` names for `root`, or nothing when it cannot be used; either way the
    /// run says why on standard error.
    pub(super) fn open(
        value: &Path,
        root: &Path,
        out: &Path,
        identity: impl FnOnce() -> Result<Identity, String>,
    ) -> Option<Self> {
        Self::open_with(value, root, out, identity, |path| fs::remove_file(path))
    }

    fn open_with(
        value: &Path,
        root: &Path,
        out: &Path,
        identity: impl FnOnce() -> Result<Identity, String>,
        remove: impl FnOnce(&Path) -> io::Result<()>,
    ) -> Option<Self> {
        let ignored = |reason: &str| {
            eprintln!("{NOTE}build cache ignored: {reason}");
        };
        let dir = usable(value, root, out).map_err(|e| ignored(&e)).ok()?;
        let identity = identity().map_err(|e| ignored(&e)).ok()?;
        let unusable = |e: &io::Error| {
            eprintln!(
                "{NOTE}build cache at {} cannot be used: {e}; the checks run without it",
                value.display()
            );
        };
        let key = hex(&Sha256::digest(root.as_os_str().as_encoded_bytes()))[..32].to_owned();
        let lock = fs::create_dir_all(&dir)
            .and_then(|()| {
                File::options()
                    .create(true)
                    .truncate(false)
                    .write(true)
                    .open(dir.join(format!("{key}.lock")))
            })
            .map_err(|e| unusable(&e))
            .ok()?;
        if let Err(reason) = private(&dir, &lock) {
            ignored(&reason);
            return None;
        }
        match lock.try_lock() {
            Ok(()) => (),
            Err(TryLockError::WouldBlock) => {
                eprintln!(
                    "{NOTE}build cache at {} is in use by another run; the checks run without it",
                    value.display()
                );
                return None;
            }
            Err(TryLockError::Error(e)) => {
                unusable(&e);
                return None;
            }
        }
        let entry = dir.join(key);
        let current = fs::create_dir_all(&entry)
            .map(|()| fs::read_to_string(entry.join(CURRENT)).ok())
            .map_err(|e| unusable(&e))
            .ok()?;
        for item in fs::read_dir(&entry).into_iter().flatten().flatten() {
            if item.path().is_dir() && current.as_deref() != item.file_name().to_str() {
                // Best effort: a crashed run's writer may still be filling it, and no
                // generation but the current one is ever read again.
                let _ = fs::remove_dir_all(item.path());
            }
        }
        let mut cache = Self {
            named: value.to_owned(),
            entry,
            _lock: lock,
            identity,
            generation: String::new(),
            reuse: None,
            started_empty: None,
        };
        match cache.reusable(current, out, remove) {
            Ok((generation, reuse)) => {
                cache.generation = generation;
                cache.reuse = Some(reuse);
            }
            Err(reason) => cache.renew(reason).map_err(|e| unusable(&e)).ok()?,
        }
        Some(cache)
    }

    /// The current generation and what the run starts from in it, when the state of the last
    /// clean run there matches this run; the state is gone once this returns.
    fn reusable(
        &self,
        current: Option<String>,
        out: &Path,
        remove: impl FnOnce(&Path) -> io::Result<()>,
    ) -> Result<(String, Reuse), String> {
        let path = self.entry.join(STATE);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Err("it holds no state".into());
            }
            Err(e) => return Err(format!("its state cannot be read: {e}")),
        };
        let value: Value =
            serde_json::from_slice(&bytes).map_err(|e| format!("its state cannot be read: {e}"))?;
        if value["format"] != FORMAT {
            return Err("its state is of another format".into());
        }
        let state: State =
            serde_json::from_value(value).map_err(|e| format!("its state cannot be read: {e}"))?;
        let current = current
            .filter(|name| {
                name.starts_with("g-")
                    && matches!(
                        Path::new(name).components().collect::<Vec<_>>()[..],
                        [Component::Normal(_)]
                    )
            })
            .ok_or("it names no current generation")?;
        if state.generation != current || !self.entry.join(&current).is_dir() {
            return Err("its state is of another generation".into());
        }
        if let Some(reason) = self.identity.difference(&state.identity) {
            return Err(reason.into());
        }
        remove(&path).map_err(|e| format!("its state cannot be removed: {e}"))?;
        // A script's run that the state does not record must be newer than this, which is
        // read from the file system's own clock.
        let marker = out.join("work/cache-started");
        let started = fs::create_dir_all(out.join("work"))
            .and_then(|()| fs::write(&marker, b""))
            .and_then(|()| fs::metadata(&marker)?.modified())
            .map_err(|e| format!("the run's start cannot be recorded: {e}"))?;
        Ok((current, Reuse::load(state, started)))
    }

    /// Start a new generation, empty, because of `reason`.
    ///
    /// # Errors
    /// When the generation's directory or its name cannot be written.
    pub(super) fn renew(&mut self, reason: impl Into<String>) -> io::Result<()> {
        let reason = reason.into();
        eprintln!(
            "{NOTE}build cache at {} starts empty: {reason}",
            self.named.display()
        );
        self.generation = generation(&self.entry)?;
        self.reuse = None;
        self.started_empty = Some(reason);
        Ok(())
    }

    /// Where the checks of the current generation run.
    pub(super) fn work(&self) -> PathBuf {
        self.entry.join(&self.generation).join("work")
    }

    /// What the run starts from, when the current generation is one an earlier run left.
    pub(super) fn take_reuse(&mut self) -> Option<Reuse> {
        self.reuse.take()
    }

    /// Record the generation's state after every check ran in it and was accepted.
    ///
    /// # Errors
    /// When the state cannot be serialised or written.
    pub(super) fn save(
        &self,
        known: Known,
        scripts: Scripts,
        hashes: &mut Hashes,
    ) -> io::Result<()> {
        let state = State {
            identity: self.identity.clone(),
            generation: self.generation.clone(),
            invocations: known
                .into_iter()
                .map(|(depfile, invocation)| RecordedInvocation {
                    files: hashes.files.remove(&depfile).flatten(),
                    depfile,
                    invocation,
                })
                .collect(),
            scripts: scripts
                .into_first_runs()
                .into_iter()
                .map(|(out_dir, seen)| RecordedScript {
                    inputs: hashes.inputs.remove(&out_dir).flatten(),
                    out_dir,
                    seen,
                })
                .collect(),
        };
        replace(&self.entry.join(STATE), &serde_json::to_vec(&state)?)
    }
}

#[cfg(all(test, unix))]
mod tests;
