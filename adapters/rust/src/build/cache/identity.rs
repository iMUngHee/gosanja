use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::super::{Launch, probe};
use super::fingerprint::hex;

/// The version of `state.json`'s layout.
pub(super) const FORMAT: u32 = 1;

/// Everything outside the recorded evidence that decides what the checks build. Only digests
/// are kept, since the environment can hold credentials of proxies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::build) struct Identity {
    pub(super) format: u32,
    /// The adapter's executable.
    pub(super) adapter: String,
    pub(super) root: PathBuf,
    /// `Cargo.lock`.
    pub(super) lock: String,
    pub(super) compiler: PathBuf,
    /// The compiler's `-vV`.
    pub(super) version: String,
    /// `cargo -V`.
    pub(super) cargo: String,
    /// Every Cargo configuration file read for the root, by name and content.
    pub(super) config: String,
    /// The checks' environment, names and values.
    pub(super) environment: String,
}

impl Identity {
    pub(super) fn difference(&self, recorded: &Self) -> Option<&'static str> {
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
pub(in crate::build) fn identity(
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
pub(super) fn environment(vars: &BTreeMap<OsString, OsString>) -> String {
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
pub(super) fn config(root: &Path, home: Option<&Path>) -> String {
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
