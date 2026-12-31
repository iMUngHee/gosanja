use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use gosanja_core::write::{self, FsSource};
use gosanja_core::{adapter, bundle, graph, publish, sidecar};
use gosanja_schema::contract::{BuildSelection, LayerRequest};

use crate::command::{Failure, INPUT_FAILED, Options, REFUSED, fail, tell, usage, write_stdout};
use crate::discover;
use crate::discover::command::{Chosen, automatic, named};
use crate::discover::nested::nested;
use crate::structure::AttachmentPolicy;

mod account;
mod multi;

use account::Account;

/// The root of an adapter run must be a directory whose entries can be looked up.
fn check_root(root: &Path) -> Result<(), Failure> {
    let shown = discover::path_line(root);
    match fs::metadata(root) {
        Ok(meta) if meta.is_dir() => fs::metadata(root.join("."))
            .map(drop)
            .map_err(|e| fail(INPUT_FAILED, format!("cannot search the root {shown}: {e}"))),
        Ok(_) => Err(fail(
            INPUT_FAILED,
            format!("the root {shown} is not a directory"),
        )),
        Err(e) => Err(fail(
            INPUT_FAILED,
            format!("cannot use the root {shown}: {e}"),
        )),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "the CLI selects one input before creating its atomic output"
)]
pub(super) fn index(options: &Options) -> Result<(), Failure> {
    if !options.positional.is_empty() {
        return Err(usage("index takes no positional argument"));
    }
    let root = options.require("--root")?;
    let out = options.require("--out")?;
    let output = Output {
        root,
        destination: out,
        bundle: options.has("--bundle"),
        include_sources: !options.has("--without-sources"),
        omit_structure: options.has("--without-structure-report"),
    };
    let adapter_argument = options.get("--adapter");
    let scopes = options.get("--scope").is_some();
    let layers = options.get("--layers");
    let named_cache = options.get("--cache");
    if scopes && (adapter_argument.is_some() || options.get("--scip").is_some()) {
        return Err(usage("--scope cannot be combined with --adapter or --scip"));
    }
    let selects = ["--target", "--features"]
        .into_iter()
        .find(|name| options.get(name).is_some());
    if let Some(name) = selects.filter(|_| scopes || options.get("--scip").is_some()) {
        return Err(usage(&format!(
            "{name} cannot be combined with --scope or --scip"
        )));
    }
    if let Some(scip) = options.get("--scip") {
        if layers.is_some() {
            return Err(usage("--scip and --layers cannot be combined"));
        }
        if named_cache.is_some() {
            return Err(usage("--cache cannot be combined with --scip"));
        }
        if adapter_argument.is_some() {
            return Err(usage("give at most one of --scip and --adapter"));
        }
        return index_scip(scip, &output);
    }
    let request = match layers {
        None => LayerRequest::ALL,
        Some(list) => list
            .to_str()
            .ok_or_else(|| usage(&format!("invalid layer list {}", list.display())))?
            .parse::<LayerRequest>()
            .map_err(|error| usage(&error))?,
    };
    let build = build_selection(options)?;
    check_root(root)?;
    if scopes {
        return multi::index(&output, options, request, named_cache);
    }
    // The output is judged first, as for every source; then nothing is described before the
    // cache is known to lie outside the root and the output.
    // A refusal decided inside the publication step keeps its own code and message.
    let mut decided = None;
    let mut decide = |failure: Failure| {
        decided = Some(failure);
        io::Error::other("decided")
    };
    let mut written = None;
    let published = output.publish(|stage| {
        let cache =
            adapter_cache(root, out).map_err(|e| decide(fail(INPUT_FAILED, e.to_string())))?;
        if let Some(chosen) = named_cache {
            outside(chosen, root, out).map_err(&mut decide)?;
        }
        let policy =
            AttachmentPolicy::from_root(root, output.omit_structure).map_err(&mut decide)?;
        let Chosen { described, others } = match adapter_argument {
            Some(which) => named(which.as_os_str()).map(|described| Chosen {
                described,
                others: Vec::new(),
            }),
            None => automatic(root),
        }
        .map_err(&mut decide)?;
        // The adapter's own directory in the named cache, judged before and after it is made,
        // since a link may lead it elsewhere.
        let adapter_dir = named_cache
            .map(|chosen| {
                let dir = chosen.join(&described.manifest().name);
                outside(&dir, root, out)?;
                fs::create_dir_all(&dir).map_err(|e| {
                    fail(
                        INPUT_FAILED,
                        format!("cannot create the cache {}: {e}", discover::path_line(&dir)),
                    )
                })?;
                outside(&dir, root, out)
            })
            .transpose()
            .map_err(&mut decide)?;
        let mut run_options = adapter::RunOptions::new(request);
        run_options.cache = adapter_dir;
        run_options.build = build;
        let sources = FsSource::new(root)?;
        fs::create_dir_all(&cache)?;
        let snapshot = sidecar::index_scope(
            &described,
            &sources,
            &cache,
            &run_options,
            &project_name(root),
        )
        .map_err(|error| {
            let code = match &error {
                sidecar::IndexError::Adapter(error) => error.exit_code(),
                sidecar::IndexError::Decode(_) => INPUT_FAILED,
            };
            decide(fail(code, error.to_string()))
        })?;
        output.save(stage, &snapshot, &sources, policy)?;
        written = Some((snapshot, others));
        Ok(())
    });
    published.map_err(|e| {
        if let Some(failure) = decided {
            return failure;
        }
        fail(e.exit_code(), e.to_string())
    })?;
    if let Some((snapshot, others)) = written {
        let beside = nested(root, &others);
        tell_account(&Account::of(out, &snapshot).beside(&beside).to_string());
    }
    Ok(())
}

/// Prints the account of a published snapshot. The snapshot is there whether or not anyone can
/// read this, so a failure to print it is told and changes no exit status.
fn tell_account(account: &str) {
    if let Err(failure) = write_stdout(account) {
        tell(format_args!("gosanja: {}", failure.message));
    }
}

/// The build that `--target` and `--features` choose.
fn build_selection(options: &Options) -> Result<BuildSelection, Failure> {
    let text = |name| {
        options
            .get(name)
            .map(|value| {
                value
                    .to_str()
                    .ok_or_else(|| usage(&format!("invalid {name} {}", value.display())))
            })
            .transpose()
    };
    BuildSelection::parse(text("--target")?, text("--features")?).map_err(|error| usage(&error))
}

fn index_scip(scip: &Path, output: &Output<'_>) -> Result<(), Failure> {
    let root = output.root;
    let sources = FsSource::new(root).map_err(|e| {
        fail(
            INPUT_FAILED,
            format!("cannot read the root {}: {e}", root.display()),
        )
    })?;
    let policy = AttachmentPolicy::from_root(root, output.omit_structure)?;
    let mut file = File::open(scip)
        .map_err(|e| fail(INPUT_FAILED, format!("cannot open {}: {e}", scip.display())))?;
    let snapshot = graph::build(&mut file, &sources, &project_name(root))
        .map_err(|e| fail(INPUT_FAILED, format!("{}: {e}", scip.display())))?;
    output
        .publish(|dir| output.save(dir, &snapshot, &sources, policy))
        .map_err(|e| fail(e.exit_code(), e.to_string()))?;
    tell_account(&Account::of(output.destination, &snapshot).to_string());
    Ok(())
}

struct Output<'a> {
    root: &'a Path,
    destination: &'a Path,
    bundle: bool,
    include_sources: bool,
    omit_structure: bool,
}

impl Output<'_> {
    fn publish(
        &self,
        write: impl FnOnce(&Path) -> io::Result<()>,
    ) -> Result<(), publish::PublishError> {
        if self.bundle {
            publish::publish_bundle(&[self.root], self.destination, |stage, file| {
                write(stage)?;
                bundle::write_archive(stage, file, false)
            })
        } else {
            publish::publish(self.root, self.destination, write)
        }
    }

    fn save(
        &self,
        stage: &Path,
        snapshot: &graph::Snapshot,
        sources: &FsSource,
        policy: Option<AttachmentPolicy>,
    ) -> io::Result<()> {
        write::write_snapshot(stage, snapshot)?;
        if self.include_sources {
            bundle::capture_sources(stage, sources, &snapshot.files)?;
        }
        if let Some(policy) = policy {
            policy.capture(stage)?;
        }
        Ok(())
    }
}

/// `path` with links resolved as far as it exists, and the rest appended.
fn resolved(path: &Path) -> io::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    let mut missing = Vec::new();
    let mut existing = path.as_path();
    loop {
        match existing.canonicalize() {
            Ok(base) => return Ok(missing.iter().rev().fold(base, |acc, part| acc.join(part))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let (Some(part), Some(parent)) = (existing.file_name(), existing.parent()) else {
                    return Err(e);
                };
                missing.push(part);
                existing = parent;
            }
            Err(e) => return Err(e),
        }
    }
}

/// The adapter cache directory, resolved but not created: it must lie neither inside the
/// indexed root nor at or beneath the output, so that a failed run leaves both as they were.
fn adapter_cache(root: &Path, out: &Path) -> io::Result<PathBuf> {
    #[cfg(target_os = "windows")]
    let cache = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let cache = std::env::home_dir().map(|home| home.join("Library/Caches"));
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::home_dir().map(|home| home.join(".cache")));
    let cache = cache
        .filter(|p| {
            p.is_absolute() && !p.components().any(|c| c == std::path::Component::ParentDir)
        })
        .ok_or_else(|| io::Error::other("cannot resolve user cache directory"))?;
    let cache = cache.join("gosanja");
    let where_it_is = resolved(&cache)?;
    if where_it_is.starts_with(root.canonicalize()?) {
        return Err(io::Error::other("user cache is inside the indexed root"));
    }
    if where_it_is.starts_with(resolved(out)?) {
        return Err(io::Error::other(format!(
            "the adapter cache {} lies in the output {}",
            discover::path_line(&cache),
            discover::path_line(out)
        )));
    }
    Ok(cache)
}

/// Where a cache the user named lies, links resolved as far as it exists. It may lie neither
/// inside the indexed root nor at or beneath the output, which the adapter's writes there would
/// change.
fn outside(cache: &Path, root: &Path, out: &Path) -> Result<PathBuf, Failure> {
    let unresolvable = |e: io::Error| {
        fail(
            INPUT_FAILED,
            format!(
                "cannot resolve the cache {}: {e}",
                discover::path_line(cache)
            ),
        )
    };
    let place = resolved(cache).map_err(unresolvable)?;
    let refused = |what: &str, which: &Path| {
        Err(fail(
            REFUSED,
            format!(
                "the cache {} lies in the {what} {}",
                discover::path_line(cache),
                discover::path_line(which)
            ),
        ))
    };
    if place.starts_with(root.canonicalize().map_err(unresolvable)?) {
        return refused("root", root);
    }
    if place.starts_with(resolved(out).map_err(unresolvable)?) {
        return refused("output", out);
    }
    Ok(place)
}

/// The display name of a project: the last component of its root.
fn project_name(root: &Path) -> String {
    root.canonicalize()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default()
}
