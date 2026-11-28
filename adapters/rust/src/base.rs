mod capture;
mod graph;
mod remap;
mod toolchain;

pub(crate) use capture::wrapper as compiler_wrapper;

use crate::index::Indexer;
use crate::index::load::{self, Request};
use crate::ownership::Ownership;
use crate::project::Project;
use crate::result::{Problem, Record};
use gosanja_schema::snapshot::Tool;
use protobuf::Message;
use scip::types::Index;
use serde_json::Value;
use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    fs, io,
    path::{Path, PathBuf},
};
use toolchain::Standing;

fn command(
    project: &Project<'_>,
    name: &str,
    args: &[&OsStr],
    code: &'static str,
) -> Result<Vec<u8>, Problem> {
    let output = project
        .run(name, args)
        .map_err(|e| Problem::new(code, e.to_string()))?;
    if !output.status.success() {
        return Err(Problem::new(code, String::from_utf8_lossy(&output.stderr)));
    }
    Ok(output.stdout)
}
/// The tool record of the program `name`, which answers `--version` with its name and version.
fn version(project: &Project<'_>, name: &str) -> Result<Tool, Problem> {
    let bytes = command(
        project,
        name,
        &[OsStr::new("--version")],
        "toolchain-missing",
    )?;
    let line = String::from_utf8_lossy(&bytes);
    let line = line.trim();
    Ok(Tool {
        name: name.into(),
        version: line
            .strip_prefix(name)
            .and_then(|rest| rest.strip_prefix(' '))
            .unwrap_or(line)
            .into(),
    })
}

fn metadata(project: &Project<'_>, flag: &str, code: &'static str) -> Result<Value, Problem> {
    let args = ["metadata", flag, "--format-version", "1"].map(OsStr::new);
    serde_json::from_slice(&command(project, "cargo", &args, code)?)
        .map_err(|e| Problem::new(code, e.to_string()))
}

fn check_documents(index: &Index, meta: &Value, root: &Path) -> Result<(), Problem> {
    if index.documents.is_empty() {
        return Err(Problem::new(
            "index-incomplete",
            "index contains no documents",
        ));
    }
    let paths: HashSet<_> = index
        .documents
        .iter()
        .map(|d| Path::new(&d.relative_path))
        .collect();
    let Some(members) = meta["workspace_members"].as_array() else {
        return Err(Problem::new(
            "index-incomplete",
            "metadata lacks workspace members",
        ));
    };
    let Some(packages) = meta["packages"].as_array() else {
        return Err(Problem::new("index-incomplete", "metadata lacks packages"));
    };
    for member in members {
        let Some(targets) = packages
            .iter()
            .find(|p| p["id"] == *member)
            .and_then(|p| p["targets"].as_array())
        else {
            return Err(Problem::new(
                "index-incomplete",
                "metadata lacks workspace member targets",
            ));
        };
        for target in targets {
            let Some(kinds) = target["kind"].as_array() else {
                return Err(Problem::new(
                    "index-incomplete",
                    "metadata lacks target kind",
                ));
            };
            let required = kinds.iter().any(|k| {
                matches!(
                    k.as_str(),
                    Some("lib" | "proc-macro" | "bin" | "cdylib" | "dylib" | "rlib" | "staticlib")
                )
            }) && target["required-features"]
                .as_array()
                .is_none_or(Vec::is_empty);
            if required {
                let Some(src) = target["src_path"].as_str() else {
                    return Err(Problem::new(
                        "index-incomplete",
                        "metadata lacks target source path",
                    ));
                };
                let src = Path::new(src);
                let resolved = src.canonicalize().unwrap_or_else(|_| src.to_owned());
                if let Ok(relative) = resolved.strip_prefix(root)
                    && !paths.contains(relative)
                {
                    return Err(Problem::new(
                        "index-incomplete",
                        format!("missing target document {}", relative.display()),
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Takes the documents of files that are not the project's out of `index`; says whether there
/// were any. The indexer counts a path package that stands in for a registry package as local.
/// What the remaining documents name in such a file, by an occurrence or a relationship, is
/// kept as an external symbol, as it would be for the registry package. A local symbol means
/// something in its own document only and is never kept.
fn drop_stand_ins(index: &mut Index, ownership: &Ownership) -> bool {
    let (kept, dropped): (Vec<_>, Vec<_>) = std::mem::take(&mut index.documents)
        .into_iter()
        .partition(|document| !ownership.stands_in(Path::new(&document.relative_path)));
    index.documents = kept;
    let mut wanted: HashSet<&str> = index
        .documents
        .iter()
        .flat_map(|document| {
            let related = document
                .symbols
                .iter()
                .flat_map(|symbol| &symbol.relationships)
                .map(|relationship| relationship.symbol.as_str());
            document
                .occurrences
                .iter()
                .map(|occurrence| occurrence.symbol.as_str())
                .chain(related)
        })
        .filter(|symbol| !symbol.starts_with("local "))
        .collect();
    for known in &index.external_symbols {
        wanted.remove(known.symbol.as_str());
    }
    let externals: Vec<_> = dropped
        .iter()
        .flat_map(|document| &document.symbols)
        .filter(|symbol| wanted.remove(symbol.symbol.as_str()))
        .cloned()
        .collect();
    index.external_symbols.extend(externals);
    !dropped.is_empty()
}

/// Notes what the index lacks or may lack because of the toolchain, the layer being `ok`:
/// a compiler outside the releases checked, and, when the project is Cargo's to describe, a
/// sysroot without the standard library's sources.
fn remark(found: &toolchain::Toolchain, cargo_project: bool, record: &mut Record) {
    if found.standing == Standing::Untested {
        record.note(
            "toolchain-untested",
            &format!(
                "the compiler, {}, is not among the releases the analyser was checked on, \
                 {}.{} to {}.{}",
                found.release,
                toolchain::LOWEST.0,
                toolchain::LOWEST.1,
                toolchain::HIGHEST.0,
                toolchain::HIGHEST.1
            ),
        );
    }
    if cargo_project && !found.sources {
        record.note(
            "sysroot-sources-missing",
            &format!(
                "{} has no standard library sources (the rust-src component); what refers \
                 to the standard library is not resolved",
                found.sysroot.display()
            ),
        );
    }
}

/// Has the adapter's own child index the project, with `sysroot` when the project is Cargo's
/// to describe, and names the analyser among the record's tools once the child is started.
fn embedded(
    project: &Project<'_>,
    graph: Option<&graph::Graph>,
    sysroot: Option<PathBuf>,
    build_messages: Option<Vec<OsString>>,
    staged: &Path,
    record: &mut Record,
) -> Result<(), Problem> {
    let failed = |error: io::Error| Problem::new("indexer-failed", error.to_string());
    let work = staged
        .parent()
        .expect("the staged SCIP file has a work directory");
    let utf8 = |text: &OsString| {
        text.to_str()
            .map(str::to_owned)
            .ok_or_else(|| failed(io::Error::other("a path that is not UTF-8")))
    };
    let request = Request {
        root: project.root.to_owned(),
        manifest: graph.map_or_else(
            || project.root.join("Cargo.toml"),
            |graph| graph.root.join("rust-project.json"),
        ),
        output: staged.to_owned(),
        sysroot,
        build_messages: build_messages
            .map(|command| command.iter().map(utf8).collect())
            .transpose()?,
        set_test: graph.is_none(),
        unit: graph.map(|_| graph::UNIT.to_owned()),
    };
    let file = work.join("index-request.json");
    fs::write(&file, request.to_json().to_string()).map_err(failed)?;
    let adapter = std::env::current_exe().map_err(failed)?;
    let output = project
        .run_with(
            &adapter,
            &[OsStr::new("index-base"), file.as_os_str()],
            &[(load::ARENAS, OsStr::new("1"))],
        )
        .map_err(failed)?;
    record.tools.push(Tool {
        name: load::TOOL.into(),
        version: load::VERSION.into(),
    });
    let said = String::from_utf8_lossy(&output.stderr);
    if output.status.success() {
        eprint!("{said}");
        Ok(())
    } else if output.status.code() == Some(i32::from(load::MACROS_UNAVAILABLE)) {
        // An index made without the project's procedural macros would look whole.
        Err(Problem::new("proc-macro-server-unavailable", said))
    } else {
        Err(Problem::new(
            "indexer-failed",
            format!("the analyser ended with {}: {said}", output.status),
        ))
    }
}

/// Has the program named `rust-analyzer` on `PATH` index the project.
fn program(
    project: &Project<'_>,
    graph: Option<&graph::Graph>,
    build_messages: Option<Vec<OsString>>,
    staged: &Path,
) -> Result<(), Problem> {
    let failed = |error: io::Error| Problem::new("indexer-failed", error.to_string());
    if graph.is_some() {
        // A graph has one crate for each compiler invocation over shared files, which only
        // the adapter's own analyser indexes crate by crate.
        return Err(failed(io::Error::other(
            "a program indexer cannot index a project built in several configurations",
        )));
    }
    let config_value = build_messages
        .map(|command| serde_json::json!({"cargo":{"buildScripts":{"overrideCommand": command}}}));
    let mut args = vec![
        OsStr::new("scip"),
        OsStr::new("."),
        OsStr::new("--output"),
        staged.as_os_str(),
    ];
    let config = staged.with_file_name("rust-analyzer-config.json");
    if let Some(value) = config_value {
        let write_config = || -> io::Result<()> {
            serde_json::to_writer(fs::File::create(&config)?, &value)?;
            Ok(())
        };
        write_config().map_err(failed)?;
        args.extend([OsStr::new("--config-path"), config.as_os_str()]);
    }
    command(project, "rust-analyzer", &args, "indexer-failed")?;
    Ok(())
}

/// The project's child environment and Cargo's locked metadata, handed to work that has to
/// run once the base layer's preconditions hold and before its indexer.
pub type BeforeIndex<'f> = dyn FnMut(&Project<'_>, &Value) + 'f;

/// The base layer's index of the project at `root`, published in `out` when it is whole.
/// `record` gains the tools that were run and what there is to say about a layer that is `ok`.
pub fn build(
    root: &Path,
    out: &Path,
    record: &mut Record,
    indexer: Indexer,
    before_index: &mut BeforeIndex<'_>,
) -> io::Result<Result<Index, Problem>> {
    if !root.join("Cargo.toml").is_file() {
        return Ok(Err(Problem::new("manifest-missing", "")));
    }
    let project = match Project::new(root, out) {
        Ok(p) => p,
        Err(problem) => return Ok(Err(problem)),
    };
    for dir in ["target", "build", "tmp"] {
        fs::create_dir_all(out.join("work").join(dir))?;
    }
    let staged = out.join("work/index.scip");
    let index = prepare(&project, &staged, record, indexer, before_index);
    if index.is_ok() {
        fs::rename(staged, out.join("index.scip"))?;
    }
    Ok(index)
}
fn prepare(
    project: &Project<'_>,
    staged: &Path,
    record: &mut Record,
    indexer: Indexer,
    before_index: &mut BeforeIndex<'_>,
) -> Result<Index, Problem> {
    record.tools.push(version(project, "cargo")?);
    if matches!(indexer, Indexer::Program) {
        record.tools.push(version(project, "rust-analyzer")?);
    }
    let unloaded = metadata(project, "--no-deps", "manifest-invalid")?;
    let workspace = unloaded["workspace_root"]
        .as_str()
        .and_then(|s| PathBuf::from(s).canonicalize().ok());
    if workspace.as_deref() != Some(project.root) {
        return Err(Problem::new("not-workspace-root", ""));
    }
    if !project.root.join("Cargo.lock").is_file() {
        return Err(Problem::new("lockfile-missing", ""));
    }
    let meta = metadata(project, "--locked", "locked-metadata-failed")?;
    let work = staged
        .parent()
        .expect("the staged SCIP file has a work directory");
    // The embedded analyser depends on the compiler's release; a program indexer brings its
    // own judgement.
    let toolchain = match indexer {
        Indexer::Embedded => Some(toolchain::find(project, work)?),
        Indexer::Program => None,
    };
    if let Some(found) = &toolchain
        && found.standing == Standing::Unsupported
    {
        return Err(Problem::new(
            "toolchain-unsupported",
            format!(
                "{} is {}; the analyser needs {}.{} or newer",
                found.compiler.display(),
                found.release,
                toolchain::LOWEST.0,
                toolchain::LOWEST.1
            ),
        ));
    }
    before_index(project, &meta);
    let failed = |error: io::Error| Problem::new("indexer-failed", error.to_string());
    let adapter = std::env::current_exe().map_err(failed)?;
    let built = capture::collect(project, work, &meta).map_err(failed)?;
    let graph = match &built {
        capture::Build::Split(capture) => {
            let compiler = toolchain.as_ref().map(|found| found.compiler.as_path());
            Some(graph::write(project, work, &meta, capture, compiler).map_err(failed)?)
        }
        capture::Build::Native | capture::Build::Replay(_) => None,
    };
    let build_messages = match &built {
        capture::Build::Replay(path) => Some(vec![
            adapter.clone().into_os_string(),
            "cargo-build-messages".into(),
            path.clone().into_os_string(),
        ]),
        capture::Build::Native | capture::Build::Split(_) => None,
    };
    match &toolchain {
        Some(found) => {
            let sysroot = graph.is_none().then(|| found.sysroot.clone());
            embedded(
                project,
                graph.as_ref(),
                sysroot,
                build_messages,
                staged,
                record,
            )?;
            remark(found, graph.is_none(), record);
        }
        None => program(project, graph.as_ref(), build_messages, staged)?,
    }
    if !staged.is_file() {
        return Err(Problem::new("indexer-failed", "index file missing"));
    }
    let bytes = fs::read(staged).map_err(|e| Problem::new("index-unreadable", e.to_string()))?;
    let mut index = Index::parse_from_bytes(&bytes)
        .map_err(|e| Problem::new("index-unreadable", e.to_string()))?;
    let restored = match &graph {
        Some(graph) => remap::restore(&mut index, project.root, graph).map(|()| true),
        None => Ok(false),
    };
    restored
        .and_then(|restored| {
            let narrowed = drop_stand_ins(&mut index, &Ownership::new(project.root, &meta));
            if restored || narrowed {
                let bytes = index.write_to_bytes().map_err(io::Error::other)?;
                fs::write(staged, bytes)?;
            }
            Ok(())
        })
        .map_err(|error| Problem::new("indexer-failed", error.to_string()))?;
    check_documents(&index, &meta, project.root)?;
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use scip::types::{Document, Occurrence, Relationship, SymbolInformation};
    use serde_json::json;

    fn information(symbol: &str) -> SymbolInformation {
        SymbolInformation {
            symbol: symbol.into(),
            ..SymbolInformation::default()
        }
    }

    fn document(path: &str, refers: &[&str], symbols: Vec<SymbolInformation>) -> Document {
        Document {
            relative_path: path.into(),
            occurrences: refers
                .iter()
                .map(|symbol| Occurrence {
                    symbol: (*symbol).into(),
                    ..Occurrence::default()
                })
                .collect(),
            symbols,
            ..Document::default()
        }
    }

    /// A root on disk with a member and a package that stands in for a registry package.
    fn stand_in() -> (tempfile::TempDir, Ownership) {
        let dir = tempfile::tempdir().expect("a directory");
        let root = dir.path().canonicalize().expect("resolvable");
        for package in ["app", "vendor/copy"] {
            fs::create_dir_all(root.join(package).join("src")).expect("mkdir");
            fs::write(root.join(package).join("src/lib.rs"), "").expect("write");
        }
        let metadata = json!({
            "packages": [
                {"id": "app", "source": null, "manifest_path": root.join("app/Cargo.toml")},
                {"id": "copy", "source": null, "manifest_path": root.join("vendor/copy/Cargo.toml")},
            ],
            "workspace_members": ["app"],
        });
        let ownership = Ownership::new(&root, &metadata);
        (dir, ownership)
    }

    fn names(symbols: &[SymbolInformation]) -> Vec<&str> {
        symbols
            .iter()
            .map(|symbol| symbol.symbol.as_str())
            .collect()
    }

    #[test]
    fn what_the_project_names_in_a_dropped_document_becomes_external_once() {
        let (_dir, ownership) = stand_in();
        let implemented = SymbolInformation {
            relationships: vec![Relationship {
                symbol: "copy Trait#".into(),
                ..Relationship::default()
            }],
            ..information("app Impl#")
        };
        let mut index = Index {
            documents: vec![
                document(
                    "app/src/lib.rs",
                    &["copy used().", "copy known().", "local 0"],
                    vec![implemented],
                ),
                document(
                    "vendor/copy/src/lib.rs",
                    &[],
                    vec![
                        information("copy unused()."),
                        information("copy Trait#"),
                        information("local 0"),
                        information("copy known()."),
                        information("copy used()."),
                    ],
                ),
            ],
            external_symbols: vec![information("copy known().")],
            ..Index::default()
        };
        assert!(drop_stand_ins(&mut index, &ownership));
        assert_eq!(index.documents.len(), 1);
        assert_eq!(index.documents[0].relative_path, "app/src/lib.rs");
        assert_eq!(
            names(&index.external_symbols),
            ["copy known().", "copy Trait#", "copy used()."]
        );
    }

    #[test]
    fn an_index_without_such_a_document_is_left_as_it_is() {
        let (_dir, ownership) = stand_in();
        let mut index = Index {
            documents: vec![document("app/src/lib.rs", &["copy used()."], Vec::new())],
            ..Index::default()
        };
        let before = index.clone();
        assert!(!drop_stand_ins(&mut index, &ownership));
        assert_eq!(index, before);
    }
}
