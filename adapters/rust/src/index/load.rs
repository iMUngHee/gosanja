//! The adapter's own child: it loads the project a request names with rust-analyzer's
//! libraries, as rust-analyzer's `scip` command would, and writes the index.

use super::files::{self, Files};
use super::scip::{self, Part, View, WORKERS};
use ::scip::types::{Metadata, TextEncoding, ToolInfo};
use ra_ap_cfg::{CfgAtom, CfgDiff};
use ra_ap_ide::{AnalysisHost, RootDatabase};
use ra_ap_ide_db::base_db::{CrateOrigin, ProcMacroLoadingError};
use ra_ap_intern::Symbol;
use ra_ap_load_cargo::{LoadCargoConfig, ProcMacroServerChoice, load_workspace};
use ra_ap_project_model::{
    CargoConfig, CfgOverrides, ProjectManifest, ProjectWorkspace, RustLibSource,
};
use ra_ap_vfs::{AbsPathBuf, Vfs};
use rustc_hash::FxHashMap;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The analyser's name in an index and in the adapter's result.
pub const TOOL: &str = "rust-analyzer";

/// The libraries' version and the number of the patch set applied to it
/// (`adapters/rust/analyser/pin.toml`).
pub const VERSION: &str = "0.0.374+gosanja.1";

/// The variable that limits glibc's allocator to so many arenas.
///
/// The worker threads would each get one, and the index's peak with them, so the adapter
/// starts this child with one. The child does not pass that on: rust-analyzer removes the
/// variable for the programs it starts, and leaves it empty for `cargo metadata`.
pub const ARENAS: &str = "MALLOC_ARENA_MAX";

/// The child's exit status when the project has procedural macros that could not be loaded.
pub const MACROS_UNAVAILABLE: u8 = 3;

/// Why the child wrote no index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// A procedural macro that a crate of the project uses could not be loaded: the
    /// toolchain's macro server is absent, does not start or speaks another protocol, or the
    /// macro's library was not built.
    Macros(String),
    Other(String),
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}

/// The stack rust-analyzer gives the thread its own commands run on.
const STACK: usize = 16 * 1024 * 1024;

/// What the child is asked to index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The directory whose files become documents, named by their paths from it.
    pub root: PathBuf,
    /// The selected platform for Cargo. A split graph sets this per compiler invocation.
    pub target: Option<String>,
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
    pub split: scip::SplitScope,
}

impl Request {
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "root": self.root,
            "target": self.target,
            "manifest": self.manifest,
            "output": self.output,
            "sysroot": self.sysroot,
            "build_messages": self.build_messages,
            "set_test": self.set_test,
            "unit": self.unit,
            "split": self.split,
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
            target: value["target"].as_str().map(str::to_owned),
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
            split: serde_json::from_value(value["split"].clone())
                .map_err(|error| format!("the request's split scope: {error}"))?,
        })
    }
}

/// Indexes what the request in the file at `path` names.
///
/// # Errors
/// What went wrong, for the adapter that started the child to report.
pub fn run(path: &Path) -> Result<(), Failure> {
    let text = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let value: Value = serde_json::from_slice(&text).map_err(|error| error.to_string())?;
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
    path.to_str()
        .unwrap_or_default()
        .parse()
        .map_err(|path| format!("{path} is not an absolute UTF-8 path"))
}

/// The cfgs the dev profile sets and the library's query of the compiler does not report.
fn dev_profile_cfgs() -> Vec<CfgAtom> {
    vec![CfgAtom::Flag(Symbol::intern("debug_assertions"))]
}

/// The settings of rust-analyzer's `scip` command, which are its defaults: every target,
/// `cfg(test)` set, and the cfg `debug_assertions` set on every crate. Two defaults are left
/// out. The command also sets `miri` on every crate, which the compiler does not in the
/// builds the adapter observes; `debug_assertions` it does set there, in the dev profile, and
/// the library asks the compiler for its cfgs as for an optimised build, which does not list
/// it.
/// And with a Cargo older than 1.89 rust-analyzer builds the build scripts through itself as
/// the compiler's wrapper, which this program is not.
fn cargo_config(request: &Request) -> Result<CargoConfig, String> {
    Ok(CargoConfig {
        all_targets: true,
        target: request.target.clone(),
        sysroot: request
            .sysroot
            .as_deref()
            .map(absolute)
            .transpose()?
            .map(RustLibSource::Path),
        run_build_script_command: request.build_messages.clone(),
        set_test: request.set_test,
        cfg_overrides: CfgOverrides {
            global: CfgDiff::new(dev_profile_cfgs(), Vec::new()),
            selective: FxHashMap::default(),
        },
        extra_env: [(ARENAS.to_owned(), None)].into_iter().collect(),
        ..CargoConfig::default()
    })
}

/// The cfg the analyser's library sets by itself on the project's crates, for code that wants
/// to know it is being analysed and not compiled.
const ANALYSED: &str = "rust_analyzer";

/// Whether a `--cfg` argument sets [`ANALYSED`], read as the compiler reads it.
fn sets_analysed(argument: &str) -> bool {
    let name = argument.trim();
    name.strip_prefix("r#").unwrap_or(name) == ANALYSED
}

/// The crates of the graph `text`, by the names the library knows them by, whose compiler
/// invocation did not set [`ANALYSED`].
fn not_given_analysed(text: &str) -> Result<Vec<String>, String> {
    let graph: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let mut given = BTreeMap::new();
    for unit in graph["crates"].as_array().ok_or("no crates")? {
        let name = unit["display_name"]
            .as_str()
            .ok_or("a crate without a name")?;
        let set = unit["cfg"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|cfg| cfg.as_str().is_some_and(sets_analysed));
        if given.insert(name, set).is_some_and(|other| other != set) {
            return Err(format!("two crates named {name} with different cfgs"));
        }
    }
    Ok(given
        .into_iter()
        .filter(|(_, set)| !set)
        .map(|(name, _)| name.to_owned())
        .collect())
}

/// Takes [`ANALYSED`] off again where the compiler was not given it, so that what is indexed
/// is what is compiled. The compiler was given it for every crate when its own account of
/// its cfgs holds it, and for one crate of a graph of compiler invocations when that
/// invocation's cfgs do. The library applies these overrides after it has set the cfg, and
/// before it adds what a build script printed.
fn unset_analysers_own_cfg(
    workspace: &mut ProjectWorkspace,
    request: &Request,
) -> Result<(), String> {
    let analysed = CfgAtom::Flag(Symbol::intern(ANALYSED));
    if workspace.rustc_cfg.contains(&analysed) {
        return Ok(());
    }
    if request.unit.is_none() {
        workspace.cfg_overrides.global = CfgDiff::new(dev_profile_cfgs(), vec![analysed]);
        return Ok(());
    }
    let graph = &request.manifest;
    let named = |error: String| format!("{}: {error}", graph.display());
    let text = std::fs::read_to_string(graph).map_err(|error| named(error.to_string()))?;
    for name in not_given_analysed(&text).map_err(named)? {
        workspace
            .cfg_overrides
            .selective
            .insert(name, CfgDiff::new(Vec::new(), vec![analysed.clone()]));
    }
    Ok(())
}

fn index(request: &Request) -> Result<(), Failure> {
    let root = absolute(&request.root)?;
    let config = cargo_config(request)?;
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(WORKERS);
    let manifest = ProjectManifest::from_manifest_file(absolute(&request.manifest)?)
        .map_err(|error| format!("{error:#}"))?;
    let mut workspace =
        ProjectWorkspace::load(manifest, &config, &|_| ()).map_err(|error| format!("{error:#}"))?;
    unset_analysers_own_cfg(&mut workspace, request)?;
    let scripts = workspace
        .run_build_scripts(&config, &|_| ())
        .map_err(|error| format!("{error:#}"))?;
    if let Some(error) = scripts.error() {
        eprintln!("build scripts: {error}");
    }
    let built = if scripts.error().is_none() {
        Built::Whole
    } else {
        Built::Partly
    };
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
    let unloaded = unloaded_macros(&db, built);
    if !unloaded.missing.is_empty() {
        return Err(Failure::Macros(format!(
            "procedural macros could not be loaded: {}",
            unloaded.missing.join("; ")
        )));
    }
    if !unloaded.left_out.is_empty() {
        eprintln!(
            "procedural macros that Cargo lists and does not build for this project: {}",
            unloaded.left_out.join(", ")
        );
    }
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
    let (parts, unread) = match &request.unit {
        None => whole(&host, &vfs, &root),
        Some(entry) => units(&host, &vfs, &root, entry),
    };
    eprintln!(
        "indexing {} files with {workers} workers, {ARENAS}={}",
        parts.iter().map(|part| part.files.len()).sum::<usize>(),
        std::env::var(ARENAS).unwrap_or_default()
    );
    let (index, mut excluded) = scip::index(
        &mut host,
        &vfs,
        &root,
        &parts,
        workers,
        scip::Options {
            metadata,
            split: &request.split,
        },
        &mut |_| (),
    );
    excluded.unread = unread;
    std::fs::write(
        request.output.with_extension("inactive"),
        serde_json::to_vec(&excluded).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    ::scip::write_message_to_file(&request.output, index)
        .map_err(|error| format!("{}: {error}", request.output.display()))?;
    Ok(())
}

/// The parts of the whole project's files, and the included files that they leave out.
fn whole(host: &AnalysisHost, vfs: &Vfs, root: &AbsPathBuf) -> (Vec<Part>, BTreeSet<String>) {
    let files = Files::of(host, vfs, root);
    let mut parts = scip::parts(&View::Any, vfs, &files.modules);
    for compiled in &files.others {
        parts.extend(scip::crate_parts(&View::Of(compiled.krate), vfs, compiled));
    }
    (parts, files.unread)
}

/// The parts of the crates whose environment has `entry`, each crate under the label the
/// entry holds, and the included files that they leave out.
fn units(
    host: &AnalysisHost,
    vfs: &Vfs,
    root: &AbsPathBuf,
    entry: &str,
) -> (Vec<Part>, BTreeSet<String>) {
    let db = host.raw_database();
    let (crates, unread) = files::by_crate(host, vfs, root);
    let parts = crates
        .into_iter()
        .filter_map(|compiled| {
            let label = ra_ap_hir::attach_db(db, || {
                let base: ra_ap_ide_db::base_db::Crate = compiled.krate.into();
                base.env(db).get(entry)
            })?;
            Some(scip::crate_parts(
                &View::Unit(compiled.krate, label),
                vfs,
                &compiled,
            ))
        })
        .flatten()
        .collect();
    (parts, unread)
}

/// How much of what Cargo planned the build before the analysis made.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Built {
    Whole,
    /// Something failed, and what depends on it was not built either.
    Partly,
}

/// What a macro crate without loaded macros means for the index.
#[derive(Debug, PartialEq, Eq)]
enum Absence {
    Harmless,
    /// Cargo's metadata lists the crate and this build does not take it, as with an optional
    /// dependency that a feature names with `?`.
    LeftOut,
    Missing,
}

/// A crate that the build gave no library, because Cargo only checked it, has none to load, and
/// the units that expand its macros use the unit that linked one; a library that exports no
/// macro has nothing to miss.
fn absence(error: &ProcMacroLoadingError, built: Built) -> Absence {
    match error {
        ProcMacroLoadingError::MissingDylibPath | ProcMacroLoadingError::NoProcMacros => {
            Absence::Harmless
        }
        ProcMacroLoadingError::NotYetBuilt if built == Built::Whole => Absence::LeftOut,
        _ => Absence::Missing,
    }
}

/// The project's procedural-macro crates that another crate depends on and whose macros
/// were not loaded. A macro crate nothing depends on is not built before the analysis, and one
/// of the toolchain's own is not the project's to load.
#[derive(Default)]
struct Unloaded {
    left_out: Vec<String>,
    /// Each with the reason.
    missing: Vec<String>,
}

fn unloaded_macros(db: &RootDatabase, built: Built) -> Unloaded {
    let mut unloaded = Unloaded::default();
    for (krate, macros) in ra_ap_hir::ProcMacros::get(db).by_crate(db) {
        let Some(error) = macros.get_error() else {
            continue;
        };
        let toolchains = matches!(
            krate.data(db).origin,
            CrateOrigin::Lang(_) | CrateOrigin::Rustc { .. }
        );
        let used = !krate
            .transitive_rev_deps(db)
            .iter()
            .all(|other| other == krate);
        if toolchains || !used {
            continue;
        }
        let name = krate
            .extra_data(db)
            .display_name
            .as_ref()
            .map_or_else(String::new, ToString::to_string);
        match absence(error, built) {
            Absence::Harmless => {}
            Absence::LeftOut => unloaded.left_out.push(name),
            Absence::Missing => unloaded.missing.push(format!("{name}: {error}")),
        }
    }
    unloaded.left_out.sort();
    unloaded.missing.sort();
    unloaded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_analyser_rejects_relative_paths_without_resolving_them() {
        assert_eq!(
            absolute(Path::new("Cargo.toml")).unwrap_err(),
            "Cargo.toml is not an absolute UTF-8 path"
        );
    }

    #[test]
    fn the_analysers_cfg_is_recognised_as_the_compiler_reads_a_cfg_argument() {
        for given in ["rust_analyzer", " rust_analyzer ", "r#rust_analyzer"] {
            assert!(sets_analysed(given), "{given:?}");
        }
        for other in [
            "rust_analyzer=\"x\"",
            "feature=\"rust_analyzer\"",
            "rust_analyzer_x",
            "not_rust_analyzer",
        ] {
            assert!(!sets_analysed(other), "{other:?}");
        }
    }

    #[test]
    fn the_crates_the_compiler_did_not_give_the_cfg_are_named() {
        let graph = json!({"crates": [
            {"display_name": "given-dep__unit_1", "cfg": ["feature=\"a\"", "rust_analyzer"]},
            {"display_name": "user__unit_2", "cfg": ["feature=\"rust_analyzer\""]},
            {"display_name": "user__unit_3", "cfg": []},
            {"display_name": "user__unit_3", "cfg": []},
        ]});
        assert_eq!(
            not_given_analysed(&graph.to_string()),
            Ok(vec!["user__unit_2".to_owned(), "user__unit_3".to_owned()])
        );
    }

    #[test]
    fn a_graph_the_rule_cannot_be_applied_to_is_refused() {
        let twice = json!({"crates": [
            {"display_name": "user", "cfg": ["rust_analyzer"]},
            {"display_name": "user", "cfg": []},
        ]});
        assert_eq!(
            not_given_analysed(&twice.to_string()),
            Err("two crates named user with different cfgs".to_owned())
        );
        let unnamed = json!({"crates": [{"cfg": []}]});
        assert_eq!(
            not_given_analysed(&unnamed.to_string()),
            Err("a crate without a name".to_owned())
        );
        assert_eq!(not_given_analysed("{}"), Err("no crates".to_owned()));
    }

    #[test]
    fn a_crate_without_a_library_or_without_macros_may_stay_unloaded() {
        for built in [Built::Whole, Built::Partly] {
            for error in [
                ProcMacroLoadingError::MissingDylibPath,
                ProcMacroLoadingError::NoProcMacros,
            ] {
                assert_eq!(absence(&error, built), Absence::Harmless, "{error}");
            }
            for error in [
                ProcMacroLoadingError::Disabled,
                ProcMacroLoadingError::FailedToBuild,
                ProcMacroLoadingError::ExpectedProcMacroArtifact,
                ProcMacroLoadingError::ProcMacroSrvError("the server said no".into()),
            ] {
                assert_eq!(absence(&error, built), Absence::Missing, "{error}");
            }
        }
        let unbuilt = ProcMacroLoadingError::NotYetBuilt;
        assert_eq!(absence(&unbuilt, Built::Whole), Absence::LeftOut);
        assert_eq!(absence(&unbuilt, Built::Partly), Absence::Missing);
    }

    #[test]
    fn a_request_reads_back_as_it_was_written() {
        let request = Request {
            root: "/project".into(),
            target: Some("aarch64-unknown-linux-gnu".into()),
            manifest: "/out/work/rust-project/rust-project.json".into(),
            output: "/out/work/index.scip".into(),
            sysroot: Some("/toolchain".into()),
            build_messages: Some(vec!["adapter".into(), "cargo-build-messages".into()]),
            set_test: false,
            unit: Some("GOSANJA_UNIT".into()),
            split: scip::SplitScope::default(),
        };
        assert_eq!(Request::from_json(&request.to_json()), Ok(request.clone()));
        let bare = Request {
            sysroot: None,
            build_messages: None,
            unit: None,
            ..request
        };
        assert_eq!(Request::from_json(&bare.to_json()), Ok(bare));
    }
}
