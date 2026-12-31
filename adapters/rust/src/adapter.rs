//! The adapter's commands.

use crate::base;
use crate::calls::{self, Outcome, build::Failure, debug::RootFiles};
use crate::index::Indexer;
use crate::index::load;
use crate::ownership::Ownership;
use crate::path::canonical;
use crate::result::{self, Layers};
use crate::{build, project, syntax};
use gosanja_schema::contract::{CACHE_VARIABLE, LayerName, LayerRequest};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::ExitCode,
};

struct Options {
    root: PathBuf,
    out: PathBuf,
    request: LayerRequest,
    target: Option<String>,
}

fn index_options(args: &[OsString], indexer: Indexer) -> Result<Options, String> {
    let mut target = None;
    let mut root = None;
    let mut out = None;
    let mut request = None;
    let mut options = args.iter();
    while let Some(name) = options.next() {
        let value = options
            .next()
            .ok_or_else(|| format!("missing value for {}", name.to_string_lossy()))?;
        match name.to_str() {
            Some("--root") if root.is_none() => root = Some(value.into()),
            Some("--out") if out.is_none() => out = Some(value.into()),
            Some("--target") if target.is_none() && matches!(indexer, Indexer::Embedded) => {
                let name = value
                    .to_str()
                    .filter(|s| gosanja_schema::snapshot::Context::is_target(s))
                    .ok_or_else(|| format!("invalid target {}", value.to_string_lossy()))?;
                target = Some(name.to_owned());
            }
            Some("--layers") if request.is_none() => {
                let list = value
                    .to_str()
                    .ok_or_else(|| format!("invalid layer list {}", value.to_string_lossy()))?;
                request = Some(list.parse()?);
            }
            _ => {
                return Err(format!(
                    "unexpected index option {}",
                    name.to_string_lossy()
                ));
            }
        }
    }
    Ok(Options {
        root: root.ok_or("missing --root")?,
        out: out.ok_or("missing --out")?,
        request: request.unwrap_or(LayerRequest::ALL),
        target,
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "the layers are run and combined in the order the contract gives them"
)]
fn index(
    root: &Path,
    out: &Path,
    request: LayerRequest,
    target: Option<&str>,
    indexer: Indexer,
) -> Result<ExitCode, io::Error> {
    if !root.is_dir() {
        eprintln!("expected a project directory at {}", root.display());
        return Ok(ExitCode::from(2));
    }
    let root = canonical(root)?;
    let Ok(resolved_out) = canonical(out) else {
        eprintln!("expected an existing output directory at {}", out.display());
        return Ok(ExitCode::from(2));
    };
    if !resolved_out.is_dir()
        || resolved_out.starts_with(&root)
        || fs::read_dir(&resolved_out)?.next().is_some()
    {
        eprintln!(
            "expected an empty output directory outside the project at {}",
            out.display()
        );
        return Ok(ExitCode::from(2));
    }
    let out = resolved_out;
    let mut record = result::Record::default();
    let want_calls = request.contains(LayerName::Calls);
    let want_syntax = request.contains(LayerName::Syntax);
    let want_build = request.contains(LayerName::Build);
    let mut metadata = None;
    let mut compiled_calls = None;
    let mut crates = BTreeSet::new();
    let mut files = None;
    let outcome = base::build(
        &root,
        &out,
        target,
        &mut record,
        indexer,
        &mut |project, meta| {
            if want_build || want_syntax {
                metadata = Some(meta.clone());
            }
            if want_calls {
                files = Some(RootFiles::owned(Ownership::new(&root, meta)));
                crates = calls::member_crates(meta);
                compiled_calls = Some(calls::compile(&out, meta, &mut |args| {
                    project.run("cargo", args)
                }));
            }
        },
    )?;
    let compiled_calls = compiled_calls.transpose()?;
    let layers = match outcome {
        Ok(index) => {
            let mut syntax = want_syntax.then(|| syntax::layer(&root, &index));
            let build_result = if let Some(meta) = metadata {
                let project = project::Project::new(&root, &out)
                    .map_err(|p| io::Error::other(p.detail))?
                    .select(target);
                let evidence = build::collect(
                    &project,
                    &out,
                    &meta,
                    &index,
                    syntax.as_ref().map(|layer| &layer.hashes),
                    std::env::var_os(CACHE_VARIABLE)
                        .map(PathBuf::from)
                        .as_deref(),
                    record
                        .context
                        .as_ref()
                        .map(|context| context.target.as_str()),
                );
                if let Some(syntax) = &mut syntax {
                    syntax
                        .tests
                        .retain(|row| evidence.eligible.contains(&row.anchor.file));
                    syntax.skipped.extend(evidence.withheld.iter().map(|file| {
                        gosanja_schema::contract::SkippedFile {
                            file: file.clone(),
                            code: gosanja_schema::contract::TEST_ROWS_INCOMPLETE.into(),
                        }
                    }));
                    syntax.skipped.sort();
                    syntax.skipped.dedup();
                }
                want_build.then(|| evidence.publish(&out)).transpose()?
            } else {
                None
            };
            let syntax = syntax
                .map(|layer| syntax::publish(layer, &out))
                .transpose()?;
            let calls = compiled_calls
                .map(|built| {
                    let mut files = files.expect("the calls build made the file map");
                    calls::finish(&out, built, |modules| {
                        let rows = calls::rows::rows(modules, &index, &mut files, &crates);
                        (rows.evidence, rows.skipped)
                    })
                })
                .transpose()?;
            Layers {
                base: Ok(()),
                syntax,
                calls,
                build: build_result,
            }
        }
        Err(problem) => Layers {
            base: Err(problem),
            syntax: want_syntax.then(|| result::failed("base-failed")),
            calls: want_calls.then(|| Outcome::failed(&Failure::new("base-failed", ""), None)),
            build: want_build.then(|| result::failed("base-failed")),
        },
    };
    result::publish(&out, layers, record)?;
    Ok(ExitCode::SUCCESS)
}
/// Runs the adapter as its command line `args` says, the program's own name left out, with
/// `indexer` making the base layer's index; the process's exit status.
#[must_use]
pub fn run(args: impl IntoIterator<Item = OsString>, indexer: Indexer) -> ExitCode {
    command(&args.into_iter().collect::<Vec<_>>(), indexer).unwrap_or_else(|error| {
        eprintln!("{error}");
        ExitCode::FAILURE
    })
}

fn command(args: &[OsString], indexer: Indexer) -> io::Result<ExitCode> {
    if let Some(result) = base::compiler_wrapper() {
        return result;
    }
    match args {
        // rust-analyzer uses this as its build-script override command.
        [cmd, path] if cmd == "cargo-build-messages" => {
            io::copy(&mut fs::File::open(path)?, &mut io::stdout().lock())?;
            Ok(ExitCode::SUCCESS)
        }
        // The adapter's own child, which makes the base layer's index.
        [cmd, request] if cmd == "index-base" => match load::run(Path::new(request)) {
            Ok(()) => Ok(ExitCode::SUCCESS),
            Err(load::Failure::Macros(error)) => {
                eprintln!("{error}");
                Ok(ExitCode::from(load::MACROS_UNAVAILABLE))
            }
            Err(load::Failure::Other(error)) => {
                eprintln!("{error}");
                Ok(ExitCode::FAILURE)
            }
        },
        [cmd] if cmd == "describe" => {
            serde_json::to_writer(io::stdout().lock(), &result::manifest(indexer))?;
            Ok(ExitCode::SUCCESS)
        }
        [cmd, opts @ ..] if cmd == "index" => match index_options(opts, indexer) {
            Ok(opts) => index(
                &opts.root,
                &opts.out,
                opts.request,
                opts.target.as_deref(),
                indexer,
            ),
            Err(error) => {
                eprintln!("{error}");
                Ok(usage())
            }
        },
        _ => Ok(usage()),
    }
}
fn usage() -> ExitCode {
    eprintln!(
        "usage: gosanja-adapter-rust describe | index --root <dir> --out <dir> [--layers <names>] [--target <triple>]"
    );
    ExitCode::from(2)
}
