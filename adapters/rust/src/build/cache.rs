//! The checks' Cargo directories and what the checks recorded about them, kept between runs in
//! the directory the caller names in `GOSANJA_CACHE_DIR`.
//!
//! A root's entry holds generations of directories. A run uses the current generation again
//! only when everything that decides what Cargo builds is as the last clean run there recorded
//! it, and it compares content, not times: the files every recorded compiler invocation read
//! and the inputs every recorded build script declared. Anything else starts a new generation,
//! whose checks run exactly as they do in a scratch directory.

mod fingerprint;
mod identity;

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::NOTE;
use super::scripts::{Scripts, Seen};
use super::units::{Invocation, Known};

pub(super) use fingerprint::{Hashes, Sources};
use fingerprint::{Inputs, file_digest, hex};
pub(super) use identity::identity;
use identity::{FORMAT, Identity};

const STATE: &str = "state.json";
const CURRENT: &str = "current";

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
