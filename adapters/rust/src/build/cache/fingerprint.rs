use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::super::{scripts::Seen, units};
use crate::path::canonical;

pub(super) fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

/// Where each package's sources lie, and whether they are a registry's or a git repository's
/// copy, which the lock fixes and Cargo does not compare by time.
#[derive(Debug, Default)]
pub(in crate::build) struct Sources(BTreeMap<String, (PathBuf, bool)>);

impl Sources {
    pub(in crate::build) fn new(meta: &Value) -> Self {
        Self(
            meta["packages"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|package| {
                    let id = package["id"].as_str()?;
                    let dir = Path::new(package["manifest_path"].as_str()?).parent()?;
                    let dir = canonical(dir).unwrap_or_else(|_| dir.to_owned());
                    let fixed = package["source"].as_str().is_some_and(fixed_source);
                    Some((id.to_owned(), (dir, fixed)))
                })
                .collect(),
        )
    }

    /// Where the package `id` lies and whether its source is fixed. A package that Cargo
    /// resolves only with some features, as `--all-features` does, is not in the metadata;
    /// its id still says its source and, for a path package, its directory.
    pub(super) fn of(&self, id: &str) -> Option<(Option<PathBuf>, bool)> {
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
    pub(super) fn fixed(&self, package: &str) -> Option<&Path> {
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

pub(super) fn file_digest(path: &Path) -> Option<String> {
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
    pub(super) paths: Vec<PathBuf>,
    /// The script declared nothing, and `paths` is its package's directory.
    pub(super) package: bool,
    digest: String,
}

impl Inputs {
    /// The inputs of a script of the package at `dir` that printed `printed`. Paths inside a
    /// fixed source are left out; without `dir`, a fixed package's relative declarations are
    /// taken to lie inside it.
    pub(super) fn of(printed: &[u8], dir: Option<&Path>, fixed: bool) -> Option<Self> {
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

    pub(super) fn unchanged(&self) -> bool {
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
pub(in crate::build) struct Hashes {
    /// By dep-info file: every file the invocation's dep-info lists, outside fixed sources.
    pub(super) files: BTreeMap<PathBuf, Option<BTreeMap<PathBuf, String>>>,
    /// By `OUT_DIR`.
    pub(super) inputs: BTreeMap<PathBuf, Option<Inputs>>,
}

impl Hashes {
    /// Take the units and scripts a check reported as this run observed them. A unit no
    /// check reported keeps what was recorded for it.
    pub(in crate::build) fn observe(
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
