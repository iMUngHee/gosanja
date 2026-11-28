//! The adapter's own child: it loads the project a request names with rust-analyzer's
//! libraries, as rust-analyzer's `scip` command would, and writes the index.

use super::scip::{self, Part, WORKERS};
use ::scip::types::{Metadata, TextEncoding, ToolInfo};
use ra_ap_cfg::{CfgAtom, CfgDiff};
use ra_ap_ide::{AnalysisHost, StaticIndex, VendoredLibrariesConfig};
use ra_ap_intern::Symbol;
use ra_ap_load_cargo::{LoadCargoConfig, ProcMacroServerChoice, load_workspace};
use ra_ap_project_model::{
    CargoConfig, CfgOverrides, ProjectManifest, ProjectWorkspace, RustLibSource,
};
use ra_ap_vfs::AbsPathBuf;
use rustc_hash::FxHashMap;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The analyser's name in an index and in the adapter's result.
pub const TOOL: &str = "rust-analyzer";

/// The libraries' version and the number of the patch set applied to it
/// (`adapters/rust/analyser/pin.toml`).
pub const VERSION: &str = "0.0.358+gosanja.1";

/// The variable that limits glibc's allocator to so many arenas.
///
/// The worker threads would each get one, and the index's peak with them, so the adapter
/// starts this child with one. The child does not pass that on: rust-analyzer removes the
/// variable for the programs it starts, and leaves it empty for `cargo metadata`.
pub const ARENAS: &str = "MALLOC_ARENA_MAX";

/// The stack rust-analyzer gives the thread its own commands run on.
const STACK: usize = 16 * 1024 * 1024;

/// What the child is asked to index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The directory whose files become documents, named by their paths from it.
    pub root: PathBuf,
    /// The project: a `Cargo.toml`, or a `rust-project.json` that describes each compiler
    /// invocation.
    pub manifest: PathBuf,
    /// Where the index is written.
    pub output: PathBuf,
    /// The toolchain's sysroot, for a Cargo project; a project description names its own.
    pub sysroot: Option<PathBuf>,
    /// The command that prints the build's messages in place of a build, when one was made.
    pub build_messages: Option<Vec<String>>,
    /// Whether crates are taken as compiled with `cfg(test)` where Cargo would say so.
    pub set_test: bool,
    /// The entry of a crate's environment that holds its unit's label, when the project is a
    /// description of compiler invocations. A file is then indexed once for each such crate
    /// that compiles it, as that crate sees it, and its documents carry the label.
    pub unit: Option<String>,
}

impl Request {
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "root": self.root,
            "manifest": self.manifest,
            "output": self.output,
            "sysroot": self.sysroot,
            "build_messages": self.build_messages,
            "set_test": self.set_test,
            "unit": self.unit,
        })
    }

    /// # Errors
    /// The field that is missing or of another type.
    pub fn from_json(value: &Value) -> Result<Self, String> {
        let path = |name: &str| {
            value[name]
                .as_str()
                .map(PathBuf::from)
                .ok_or_else(|| format!("the request has no {name}"))
        };
        let strings = |value: &Value, name: &str| {
            value
                .as_array()
                .and_then(|list| {
                    list.iter()
                        .map(|one| one.as_str().map(str::to_owned))
                        .collect()
                })
                .ok_or_else(|| format!("the request's {name} is no list of strings"))
        };
        Ok(Self {
            root: path("root")?,
            manifest: path("manifest")?,
            output: path("output")?,
            sysroot: value["sysroot"].as_str().map(PathBuf::from),
            build_messages: match &value["build_messages"] {
                Value::Null => None,
                command => Some(strings(command, "build_messages")?),
            },
            set_test: value["set_test"]
                .as_bool()
                .ok_or("the request has no set_test")?,
            unit: value["unit"].as_str().map(str::to_owned),
        })
    }
}

/// Indexes what the request in the file at `path` names.
///
/// # Errors
/// What went wrong, for the adapter that started the child to report.
pub fn run(path: &Path) -> Result<(), String> {
    let text = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let value = serde_json::from_slice(&text).map_err(|error| error.to_string())?;
    let request = Request::from_json(&value)?;
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(STACK)
            .spawn_scoped(scope, || index(&request))
            .map_err(|error| error.to_string())?
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

fn absolute(path: &Path) -> Result<AbsPathBuf, String> {
    AbsPathBuf::try_from(path.to_str().unwrap_or_default())
        .map_err(|path| format!("{path} is not an absolute UTF-8 path"))
}

/// The settings of rust-analyzer's `scip` command, which are its defaults: every target,
/// `cfg(test)` set, and the cfgs `debug_assertions` and `miri` set on every crate. One default
/// is left out: with a Cargo older than 1.89 rust-analyzer builds the build scripts through
/// itself as the compiler's wrapper, which this program is not.
fn cargo_config(request: &Request) -> Result<CargoConfig, String> {
    Ok(CargoConfig {
        all_targets: true,
        sysroot: request
            .sysroot
            .as_deref()
            .map(absolute)
            .transpose()?
            .map(RustLibSource::Path),
        run_build_script_command: request.build_messages.clone(),
        set_test: request.set_test,
        cfg_overrides: CfgOverrides {
            global: CfgDiff::new(
                ["debug_assertions", "miri"]
                    .map(|flag| CfgAtom::Flag(Symbol::intern(flag)))
                    .to_vec(),
                Vec::new(),
            ),
            selective: FxHashMap::default(),
        },
        extra_env: [(ARENAS.to_owned(), None)].into_iter().collect(),
        ..CargoConfig::default()
    })
}

fn index(request: &Request) -> Result<(), String> {
    let root = absolute(&request.root)?;
    let config = cargo_config(request)?;
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(WORKERS);
    let manifest = ProjectManifest::from_manifest_file(absolute(&request.manifest)?)
        .map_err(|error| format!("{error:#}"))?;
    let mut workspace =
        ProjectWorkspace::load(manifest, &config, &|_| ()).map_err(|error| format!("{error:#}"))?;
    let scripts = workspace
        .run_build_scripts(&config, &|_| ())
        .map_err(|error| format!("{error:#}"))?;
    if let Some(error) = scripts.error() {
        eprintln!("build scripts: {error}");
    }
    workspace.set_build_scripts(scripts);
    let load = LoadCargoConfig {
        load_out_dirs_from_check: true,
        with_proc_macro_server: ProcMacroServerChoice::Sysroot,
        prefill_caches: false,
        num_worker_threads: workers,
        proc_macro_processes: 2,
    };
    let (db, vfs, _macros) = load_workspace(workspace, &config.extra_env, &load)
        .map_err(|error| format!("{error:#}"))?;
    let mut host = AnalysisHost::with_database(db);
    let metadata = Metadata {
        tool_info: Some(ToolInfo {
            name: TOOL.to_owned(),
            version: VERSION.to_owned(),
            ..ToolInfo::default()
        })
        .into(),
        project_root: format!("file://{root}"),
        text_document_encoding: TextEncoding::UTF8.into(),
        ..Metadata::default()
    };
    let parts = match &request.unit {
        None => {
            let analysis = host.analysis();
            let files = StaticIndex::files_to_index(
                &analysis,
                VendoredLibrariesConfig::Included {
                    workspace_root: &root.clone().into(),
                },
            );
            scip::parts(None, &files)
        }
        Some(entry) => units(&host, &root, entry),
    };
    eprintln!(
        "indexing {} files with {workers} workers, {ARENAS}={}",
        parts.iter().map(|part| part.files.len()).sum::<usize>(),
        std::env::var(ARENAS).unwrap_or_default()
    );
    let index = scip::index(
        &mut host,
        &vfs,
        &root,
        &parts,
        workers,
        metadata,
        &mut |_| (),
    );
    ::scip::write_message_to_file(&request.output, index)
        .map_err(|error| format!("{}: {error}", request.output.display()))
}

/// The parts of the crates whose environment has `entry`, each crate under the label the
/// entry holds: the crate's files among those the `scip` command would index.
fn units(host: &AnalysisHost, root: &AbsPathBuf, entry: &str) -> Vec<Part> {
    let analysis = host.analysis();
    let db = host.raw_database();
    let crates = StaticIndex::crate_files(
        &analysis,
        VendoredLibrariesConfig::Included {
            workspace_root: &root.clone().into(),
        },
    );
    crates
        .into_iter()
        .filter_map(|(krate, files)| {
            let label = ra_ap_hir::attach_db(db, || {
                let base: ra_ap_ide_db::base_db::Crate = krate.into();
                base.env(db).get(entry)
            })?;
            Some(scip::parts(Some(&(krate, label)), &files))
        })
        .flatten()
        .collect()
}
