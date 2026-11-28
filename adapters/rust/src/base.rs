mod capture;
mod graph;
mod remap;

pub(crate) use capture::wrapper as compiler_wrapper;

use crate::ownership::Ownership;
use crate::project::Project;
use crate::result::Problem;
use gosanja_schema::snapshot::Tool;
use protobuf::Message;
use scip::types::Index;
use serde_json::Value;
use std::{
    collections::HashSet,
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};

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

/// The project's child environment and Cargo's locked metadata, handed to work that has to
/// run once the base layer's preconditions hold and before its indexer.
pub type BeforeIndex<'f> = dyn FnMut(&Project<'_>, &Value) + 'f;

/// What makes the base layer's index.
#[derive(Debug, Clone, Copy)]
pub enum Indexer {
    /// The program named `rust-analyzer` on `PATH`, run as its `scip` command is.
    Program,
}

impl Indexer {
    /// The program run through the project's environment.
    fn program(self) -> &'static str {
        match self {
            Self::Program => "rust-analyzer",
        }
    }
}

pub fn build(
    root: &Path,
    out: &Path,
    tools: &mut Vec<Tool>,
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
    let index = prepare(&project, &staged, tools, indexer, before_index);
    if index.is_ok() {
        fs::rename(staged, out.join("index.scip"))?;
    }
    Ok(index)
}
fn prepare(
    project: &Project<'_>,
    staged: &Path,
    tools: &mut Vec<Tool>,
    indexer: Indexer,
    before_index: &mut BeforeIndex<'_>,
) -> Result<Index, Problem> {
    for name in ["cargo", indexer.program()] {
        let bytes = command(
            project,
            name,
            &[OsStr::new("--version")],
            "toolchain-missing",
        )?;
        let line = String::from_utf8_lossy(&bytes);
        let line = line.trim();
        let version = line
            .strip_prefix(name)
            .and_then(|s| s.strip_prefix(' '))
            .unwrap_or(line);
        tools.push(Tool {
            name: name.into(),
            version: version.into(),
        });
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
    before_index(project, &meta);
    let work = staged
        .parent()
        .expect("the staged SCIP file has a work directory");
    let mut graph = None;
    let config_value = match capture::collect(project, work, &meta)
        .map_err(|error| Problem::new("indexer-failed", error.to_string()))?
    {
        capture::Build::Native => None,
        capture::Build::Replay(path) => {
            let adapter = std::env::current_exe()
                .map_err(|error| Problem::new("indexer-failed", error.to_string()))?;
            Some(
                serde_json::json!({"cargo":{"buildScripts":{"overrideCommand":[
                    adapter, "cargo-build-messages", path
                ]}}}),
            )
        }
        capture::Build::Split(capture) => {
            graph = Some(
                graph::write(project, work, &meta, &capture)
                    .map_err(|error| Problem::new("indexer-failed", error.to_string()))?,
            );
            Some(serde_json::json!({"cfg":{"setTest":false}}))
        }
    };
    let index_root = graph
        .as_ref()
        .map_or(OsStr::new("."), |graph| graph.root.as_os_str());
    let mut args = vec![
        OsStr::new("scip"),
        index_root,
        OsStr::new("--output"),
        staged.as_os_str(),
    ];
    let config = work.join("rust-analyzer-config.json");
    if let Some(value) = config_value {
        let write_config = || -> io::Result<()> {
            serde_json::to_writer(fs::File::create(&config)?, &value)?;
            Ok(())
        };
        write_config().map_err(|error| Problem::new("indexer-failed", error.to_string()))?;
        args.extend([OsStr::new("--config-path"), config.as_os_str()]);
    }
    command(project, indexer.program(), &args, "indexer-failed")?;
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
