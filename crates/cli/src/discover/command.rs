use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::io::{self, Write};
use std::path::Path;

use gosanja_core::adapter;

use crate::command::{Failure, INPUT_FAILED, REFUSED, fail, tell, usage, written};
use crate::discover::nested::{Marked, is_plain, nested, scopes};
use crate::discover::{self, Search};

pub(crate) fn run(rest: &[OsString]) -> Result<(), Failure> {
    match rest {
        [subcommand] if subcommand == "list" => list(),
        [subcommand, which] if subcommand == "describe" => {
            let described = named(which)?;
            let mut stdout = io::stdout().lock();
            written(
                serde_json::to_writer(&mut stdout, described.manifest())
                    .map_err(io::Error::from)
                    .and_then(|()| writeln!(stdout)),
            )
        }
        _ => Err(usage(
            "expected adapter list or adapter describe <name or path>",
        )),
    }
}

fn discovery_failure(error: &discover::DiscoveryError) -> Failure {
    fail(INPUT_FAILED, error.to_string())
}

/// The adapter an `--adapter` or `adapter describe` argument names, described once: a program
/// path starts that program, a name starts the installed adapter of that name.
pub(crate) fn named(which: &OsStr) -> Result<adapter::Described, Failure> {
    if discover::is_path_argument(which, cfg!(windows)) {
        let path = Path::new(which);
        let invocation = std::path::absolute(path)
            .and_then(|program| adapter::Invocation::new(program, Vec::new()))
            .map_err(|e| fail(INPUT_FAILED, format!("{}: {e}", path.display())))?;
        return adapter::describe(invocation).map_err(|e| fail(e.exit_code(), e.to_string()));
    }
    let search = Search::from_environment();
    let Some(name) = which.to_str().filter(|n| discover::is_adapter_name(n)) else {
        return Err(fail(
            REFUSED,
            format!(
                "{} is neither a path nor an adapter name (lower-case letters, digits and -); \
                 searched {}",
                discover::one_line(&which.to_string_lossy()),
                search.describe_directories()
            ),
        ));
    };
    let installed = search.installed().map_err(|e| discovery_failure(&e))?;
    let Some(found) = installed.into_iter().find(|i| i.name == name) else {
        return Err(fail(
            REFUSED,
            format!(
                "no adapter named {name} is installed; searched {}",
                search.describe_directories()
            ),
        ));
    };
    found.describe().map_err(|reason| {
        fail(
            reason.exit_code(),
            format!("{}: {reason}", discover::path_line(&found.path)),
        )
    })
}

/// An adapter that a root's marker chose, and the usable ones that it did not choose.
pub(crate) struct Chosen {
    pub described: adapter::Described,
    pub others: Vec<Marked>,
}

fn marked(described: &adapter::Described) -> Marked {
    let manifest = described.manifest();
    Marked {
        name: manifest.name.clone(),
        markers: manifest.markers.iter().flatten().cloned().collect(),
    }
}

/// What to do about a root without a marker, by the projects that lie below it.
fn no_marker(root: &Path, adapters: &[Marked]) -> String {
    let root_line = discover::path_line(root);
    let below = nested(root, adapters);
    let mut message = format!("no installed adapter has a marker file in {root_line}\n");
    for adapter in adapters {
        let _ = write!(message, "  {}: ", adapter.name);
        if adapter.markers.is_empty() {
            message.push_str("no markers");
        } else {
            let markers: Vec<_> = adapter
                .markers
                .iter()
                .map(|m| discover::one_line(m))
                .collect();
            let _ = write!(message, "markers {}", markers.join(", "));
        }
        let folders = below.iter().find(|one| one.adapter == adapter.name);
        match folders.map(|one| one.folders.as_slice()) {
            None | Some([]) => {}
            Some([folder]) => {
                let _ = write!(message, ", found in {}", discover::one_line(folder));
            }
            Some(folders @ [first, ..]) => {
                let _ = write!(
                    message,
                    ", found in {} folders such as {}",
                    folders.len(),
                    discover::one_line(first)
                );
            }
        }
        message.push('\n');
    }
    let folders: Vec<_> = below.iter().flat_map(|one| &one.folders).collect();
    match folders.as_slice() {
        [] => {}
        [folder] => {
            let place = discover::path_line(&root.join(folder));
            let place = if is_plain(&place) { &place } else { "<folder>" };
            let _ = writeln!(message, "index it with --root {place}");
        }
        _ => {
            message.push_str("index one with --root <folder>, or several together with ");
            // On a line of its own, so that it can be copied whole.
            let _ = match scopes(None, &below) {
                Some(scopes) => writeln!(message, "options such as:\n  {scopes}"),
                None => writeln!(message, "--scope <adapter>=<folder> for each"),
            };
        }
    }
    message
}

/// The adapter whose marker file is in `root`, among the usable installed ones.
pub(crate) fn automatic(root: &Path) -> Result<Chosen, Failure> {
    const ALTERNATIVES: &str =
        "name one with --adapter <name or path>, or index a SCIP file with --scip <file>";
    let search = Search::from_environment();
    let installed = search.installed().map_err(|e| discovery_failure(&e))?;
    let mut usable = Vec::new();
    for adapter in installed {
        match adapter.describe() {
            Ok(described) => usable.push((adapter, described)),
            Err(reason) => tell(format_args!(
                "gosanja: the adapter {} at {} is unusable: {reason}",
                adapter.name,
                discover::path_line(&adapter.path)
            )),
        }
    }
    // Every marker of every usable adapter is inspected before anything is decided.
    let mut candidates = Vec::new();
    for (index, (_, described)) in usable.iter().enumerate() {
        if discover::is_candidate(root, described.manifest()).map_err(|e| discovery_failure(&e))? {
            candidates.push(index);
        }
    }
    match candidates.as_slice() {
        [chosen] => {
            let described = usable.remove(*chosen).1;
            let others = usable.iter().map(|(_, other)| marked(other)).collect();
            Ok(Chosen { described, others })
        }
        [] if usable.is_empty() => Err(fail(
            REFUSED,
            format!(
                "no usable adapter is installed; searched {}\n{ALTERNATIVES}",
                search.describe_directories()
            ),
        )),
        [] => {
            let adapters: Vec<_> = usable.iter().map(|(_, one)| marked(one)).collect();
            Err(fail(REFUSED, no_marker(root, &adapters) + ALTERNATIVES))
        }
        several => {
            let names: Vec<_> = several.iter().map(|i| usable[*i].0.name.as_str()).collect();
            let scopes: Vec<_> = names.iter().map(|n| format!("--scope {n}=.")).collect();
            Err(fail(
                REFUSED,
                format!(
                    "several installed adapters have a marker file in {}: {}\n\
                     name one with --adapter <name>, or index them together with these options:\n  {}",
                    discover::path_line(root),
                    names.join(", "),
                    scopes.join(" ")
                ),
            ))
        }
    }
}

/// `adapter list`: one block per installed adapter, in name order.
fn list() -> Result<(), Failure> {
    let search = Search::from_environment();
    let installed = search.installed().map_err(|e| discovery_failure(&e))?;
    let mut text = String::new();
    if installed.is_empty() {
        text.push_str("no adapters installed\n");
        for directory in search.directories() {
            let _ = writeln!(text, "  searched {}", discover::path_line(directory));
        }
    }
    let path = std::env::var_os("PATH");
    for adapter in &installed {
        let outcome = adapter.describe();
        text.push_str(&discover::list_block(adapter, &outcome, path.as_deref()));
    }
    written(io::stdout().lock().write_all(text.as_bytes()))
}
