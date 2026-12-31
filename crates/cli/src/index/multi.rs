use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use gosanja_core::adapter::{Described, RunOptions};
use gosanja_core::compose::{IndexedScope, ScopeInput, compose};
use gosanja_core::graph::is_valid_path;
use gosanja_core::sidecar::{self, IndexError};
use gosanja_core::write::{self, FsSource, SnapshotFiles};
use gosanja_core::{bundle, validate};
use gosanja_schema::contract::{LayerName, LayerRequest};
use gosanja_schema::snapshot::{
    AdapterInfo, FailedDetail, GapKind, GapRow, Layer, LayerState, Layers, Project, Scope,
};
use sha2::{Digest, Sha256};

use super::{Account, Output, adapter_cache, outside, project_name, resolved, tell_account};
use crate::command::{Failure, INPUT_FAILED, Options, REFUSED, fail, tell, usage};
use crate::discover::{self, Search, Unusable};
use crate::structure::AttachmentPolicy;

struct Request {
    path: String,
    adapter: String,
    root: Option<PathBuf>,
}

fn requests(
    root: &Path,
    values: impl Iterator<Item = impl AsRef<Path>>,
) -> Result<Vec<Request>, Failure> {
    let mut declared = BTreeSet::new();
    for value in values {
        let value = value.as_ref();
        let (adapter, path) = value
            .to_str()
            .and_then(|word| word.split_once('='))
            .filter(|(adapter, path)| {
                discover::is_adapter_name(adapter)
                    && (*path == "." || !path.contains('\0') && is_valid_path(path))
            })
            .ok_or_else(|| {
                usage(&format!(
                    "invalid scope {}: expected <adapter>=<relative-directory>",
                    discover::path_line(value)
                ))
            })?;
        if !declared.insert((path.to_owned(), adapter.to_owned())) {
            return Err(usage(&format!("scope {adapter}={path} given twice")));
        }
    }
    if declared.len() < 2 {
        return Err(usage("give at least two --scope options"));
    }
    declared
        .into_iter()
        .map(|(path, adapter)| {
            let directory = if path == "." {
                root.to_owned()
            } else {
                root.join(&path)
            };
            let physical =
                resolved(&directory).map_err(|error| fail(INPUT_FAILED, error.to_string()))?;
            if physical != directory || !physical.starts_with(root) {
                return Err(fail(
                    REFUSED,
                    format!(
                        "scope {adapter}={path} is not a canonical directory within the project"
                    ),
                ));
            }
            let root = match fs::metadata(&physical) {
                Ok(metadata) if metadata.is_dir() => Some(physical),
                Ok(_) => {
                    return Err(fail(
                        REFUSED,
                        format!("scope {adapter}={path} is not a directory"),
                    ));
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                Err(error) => {
                    return Err(fail(
                        INPUT_FAILED,
                        format!("cannot inspect scope {adapter}={path}: {error}"),
                    ));
                }
            };
            Ok(Request {
                path,
                adapter,
                root,
            })
        })
        .collect()
}

pub(super) fn index(
    output: &Output<'_>,
    options: &Options,
    request: LayerRequest,
    named_cache: Option<&Path>,
) -> Result<(), Failure> {
    let root = output
        .root
        .canonicalize()
        .map_err(|error| fail(INPUT_FAILED, error.to_string()))?;
    let requests = requests(&root, options.all("--scope"))?;
    let mut decided = None;
    let mut decide = |failure| {
        decided = Some(failure);
        io::Error::other("scope preparation failed")
    };
    let mut account = String::new();
    let result = output.publish(|stage| {
        let scratch = adapter_cache(&root, output.destination)?;
        let cache = named_cache
            .map(|path| outside(path, &root, output.destination))
            .transpose()
            .map_err(&mut decide)?;
        let policy =
            AttachmentPolicy::from_root(&root, output.omit_structure).map_err(&mut decide)?;
        let wanted: BTreeSet<_> = requests
            .iter()
            .filter(|run| run.root.is_some())
            .map(|run| run.adapter.as_str())
            .collect();
        let adapters = Search::from_environment()
            .installed()
            .map_err(|error| io::Error::other(error.to_string()))?
            .into_iter()
            .filter(|program| wanted.contains(program.name.as_str()))
            .map(|program| {
                let described = program.describe();
                (program.name, described)
            })
            .collect::<BTreeMap<_, _>>();
        fs::create_dir_all(&scratch)?;
        let name = project_name(&root);
        let mut parts = Vec::with_capacity(requests.len());
        for run in requests {
            let cache = cache
                .as_deref()
                .filter(|_| {
                    run.root.is_some() && adapters.get(&run.adapter).is_some_and(Result::is_ok)
                })
                .map(|cache| scope_cache(cache, &root, output.destination, &run))
                .transpose()
                .map_err(&mut decide)?;
            let described = adapters.get(&run.adapter);
            parts.push(index_scope(
                run, described, &scratch, cache, request, &name,
            )?);
        }
        let snapshot = compose(Project { name }, parts)?;
        write::write_composite(stage, &snapshot)?;
        account = Account::of_scopes(output.destination, &snapshot).to_string();
        let source = FsSource::new(&root)?;
        let files = SnapshotFiles::read(stage);
        let diagnostics = validate::validate(&files, Some(&source)).map_err(io::Error::other)?;
        if let Some(problem) = diagnostics.first() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                problem.to_string(),
            ));
        }
        if let Some(policy) = policy {
            policy.capture(stage)?;
        }
        if output.include_sources {
            bundle::capture_sources(stage, &source, snapshot.files())?;
        }
        Ok(())
    });
    result
        .map_err(|error| decided.unwrap_or_else(|| fail(error.exit_code(), error.to_string())))?;
    tell_account(&account);
    Ok(())
}

fn scope_cache(cache: &Path, root: &Path, out: &Path, run: &Request) -> Result<PathBuf, Failure> {
    let mut digest = String::with_capacity(64);
    for byte in Sha256::digest(run.path.as_bytes()) {
        write!(digest, "{byte:02x}").expect("writing to a string succeeds");
    }
    let dir = cache
        .join(".gosanja-scopes")
        .join(&run.adapter)
        .join(digest);
    outside(&dir, root, out)?;
    fs::create_dir_all(&dir).map_err(|error| {
        fail(
            INPUT_FAILED,
            format!(
                "cannot create the cache {}: {error}",
                discover::path_line(&dir)
            ),
        )
    })?;
    outside(&dir, root, out)
}

fn index_scope(
    run: Request,
    described: Option<&Result<Described, Unusable>>,
    scratch: &Path,
    cache: Option<PathBuf>,
    request: LayerRequest,
    name: &str,
) -> io::Result<ScopeInput> {
    let Some(root) = &run.root else {
        return Ok(unavailable(run, Unavailable::RootMissing, None, request));
    };
    let described = match described {
        None => return Ok(unavailable(run, Unavailable::AdapterMissing, None, request)),
        Some(Err(reason)) => {
            tell(format_args!("gosanja: {}: {reason}", run.adapter));
            return Ok(unavailable(run, Unavailable::DescribeFailed, None, request));
        }
        Some(Ok(described)) => described,
    };
    let sources = FsSource::new(root)?;
    let mut options = RunOptions::new(request);
    options.cache = cache;
    let graph = match sidecar::index_scope(described, &sources, scratch, &options, name) {
        Ok(graph) => graph,
        Err(error) => {
            let reason = match &error {
                IndexError::Adapter(_) => Unavailable::IndexFailed,
                IndexError::Decode(_) => Unavailable::InvalidBase,
            };
            tell(format_args!(
                "gosanja: {}={}: {error}",
                run.adapter, run.path
            ));
            return Ok(unavailable(run, reason, Some(described), request));
        }
    };
    match IndexedScope::admit(run.path.clone(), graph, &sources) {
        Ok(graph) => Ok(ScopeInput::Indexed(Box::new(graph))),
        Err(error) => {
            tell(format_args!(
                "gosanja: {}={}: {error}",
                run.adapter, run.path
            ));
            Ok(unavailable(
                run,
                Unavailable::InvalidBase,
                Some(described),
                request,
            ))
        }
    }
}

#[derive(Clone, Copy)]
enum Unavailable {
    RootMissing,
    AdapterMissing,
    DescribeFailed,
    IndexFailed,
    InvalidBase,
}

impl Unavailable {
    fn code(self) -> &'static str {
        match self {
            Self::RootMissing => "scope-root-missing",
            Self::AdapterMissing => "adapter-not-installed",
            Self::DescribeFailed => "adapter-describe-failed",
            Self::IndexFailed => "adapter-index-failed",
            Self::InvalidBase => "adapter-base-invalid",
        }
    }

    fn base(self) -> LayerState {
        match self {
            Self::RootMissing | Self::AdapterMissing => LayerState::Absent,
            Self::DescribeFailed | Self::IndexFailed | Self::InvalidBase => LayerState::Failed,
        }
    }
}

fn unavailable(
    run: Request,
    reason: Unavailable,
    described: Option<&Described>,
    request: LayerRequest,
) -> ScopeInput {
    let mut gap = GapRow::new(GapKind::ScopeUnavailable, "core:scope");
    gap.layer = Some(Layer::Base);
    gap.code = Some(reason.code().to_owned());
    tell(format_args!(
        "gosanja: {}={}: {}",
        run.adapter,
        run.path,
        reason.code()
    ));
    let mut gaps = vec![gap];
    let manifest = described.map(Described::manifest);
    let mut optional = |name: LayerName, layer: Layer| {
        if !request.contains(name) {
            return LayerState::NotRequested;
        }
        let Some(manifest) = manifest else {
            return LayerState::Absent;
        };
        let offered = manifest.layers.contains(&name);
        let kind = if offered {
            GapKind::FailedLayer
        } else {
            GapKind::MissingLayer
        };
        let mut gap = GapRow::new(kind, format!("adapter:{}/{}", manifest.name, name.as_str()));
        gap.layer = Some(layer);
        if offered {
            gap.detail = Some(FailedDetail::BaseUnavailable);
            gap.code = Some("base-unavailable".to_owned());
        }
        gaps.push(gap);
        if offered {
            LayerState::Failed
        } else {
            LayerState::Absent
        }
    };
    ScopeInput::Unavailable {
        scope: Box::new(Scope {
            id: None,
            requested_adapter: Some(run.adapter),
            path: run.path,
            adapter: manifest.map(|manifest| AdapterInfo {
                name: manifest.name.clone(),
                version: manifest.version.clone(),
                contract: manifest.contract.clone(),
            }),
            context: None,
            indexers: Vec::new(),
            builds: Vec::new(),
            layers: Layers {
                base: reason.base(),
                syntax: optional(LayerName::Syntax, Layer::Syntax),
                calls: optional(LayerName::Calls, Layer::Calls),
                build: optional(LayerName::Build, Layer::Build),
            },
        }),
        gaps,
    }
}
