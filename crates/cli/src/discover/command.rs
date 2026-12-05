use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::io::{self, Write};
use std::path::Path;

use gosanja_core::adapter;

use crate::command::{Failure, INPUT_FAILED, REFUSED, fail, usage};
use crate::discover::{self, Search};

pub(crate) fn run(rest: &[OsString]) -> Result<(), Failure> {
    match rest {
        [subcommand] if subcommand == "list" => list(),
        [subcommand, which] if subcommand == "describe" => {
            let described = named(which)?;
            let mut stdout = io::stdout().lock();
            serde_json::to_writer(&mut stdout, described.manifest())
                .map_err(|e| fail(INPUT_FAILED, e.to_string()))?;
            writeln!(stdout).map_err(|e| fail(INPUT_FAILED, e.to_string()))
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

/// The adapter whose marker file is in `root`, among the usable installed ones.
pub(crate) fn automatic(root: &Path) -> Result<adapter::Described, Failure> {
    const ALTERNATIVES: &str =
        "name one with --adapter <name or path>, or index a SCIP file with --scip <file>";
    let search = Search::from_environment();
    let installed = search.installed().map_err(|e| discovery_failure(&e))?;
    let mut usable = Vec::new();
    for adapter in installed {
        match adapter.describe() {
            Ok(described) => usable.push((adapter, described)),
            Err(reason) => eprintln!(
                "gosanja: the adapter {} at {} is unusable: {reason}",
                adapter.name,
                discover::path_line(&adapter.path)
            ),
        }
    }
    // Every marker of every usable adapter is inspected before anything is decided.
    let mut candidates = Vec::new();
    for (index, (_, described)) in usable.iter().enumerate() {
        if discover::is_candidate(root, described.manifest()).map_err(|e| discovery_failure(&e))? {
            candidates.push(index);
        }
    }
    let root_line = discover::path_line(root);
    match candidates.as_slice() {
        [chosen] => Ok(usable.swap_remove(*chosen).1),
        [] if usable.is_empty() => Err(fail(
            REFUSED,
            format!(
                "no usable adapter is installed; searched {}\n{ALTERNATIVES}",
                search.describe_directories()
            ),
        )),
        [] => {
            let mut message = format!("no installed adapter has a marker file in {root_line}\n");
            for (adapter, described) in &usable {
                let markers: Vec<_> = described
                    .manifest()
                    .markers
                    .iter()
                    .flatten()
                    .map(|m| discover::one_line(m))
                    .collect();
                if markers.is_empty() {
                    let _ = writeln!(message, "  {}: no markers", adapter.name);
                } else {
                    let _ = writeln!(
                        message,
                        "  {}: markers {}",
                        adapter.name,
                        markers.join(", ")
                    );
                }
            }
            message.push_str(ALTERNATIVES);
            Err(fail(REFUSED, message))
        }
        several => {
            let names: Vec<_> = several.iter().map(|i| usable[*i].0.name.as_str()).collect();
            Err(fail(
                REFUSED,
                format!(
                    "several installed adapters have a marker file in {root_line}: {}; \
                     name one with --adapter <name>",
                    names.join(", ")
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
    io::stdout()
        .lock()
        .write_all(text.as_bytes())
        .map_err(|e| fail(INPUT_FAILED, e.to_string()))
}
