//! What a change to a definition can affect, by the uses that one snapshot recorded.

use std::collections::BTreeSet;
use std::io::{self, Write as _};

use crate::command::{Failure, Options, REFUSED, fail, usage, written};
use crate::input::{Checked, checked_with_sources};

mod context;
mod graph;
mod reach;
mod target;
mod text;
mod unknown;

pub(super) use context::context;
use graph::Graph;
use reach::Reach;
use text::{Detail, Report};
use unknown::Words;

pub(super) fn impact(options: &Options) -> Result<(), Failure> {
    let [path, texts @ ..] = options.positional.as_slice() else {
        return Err(usage("impact takes a snapshot"));
    };
    if texts.is_empty() {
        return Err(usage(
            "impact takes a definition or file after the snapshot",
        ));
    }
    let texts: Vec<_> = texts
        .iter()
        .map(|text| text.to_str())
        .collect::<Option<_>>()
        .ok_or_else(|| usage("a definition or file must be UTF-8"))?;
    let depth = options.get("--depth").map(|depth| {
        depth
            .to_str()
            .and_then(|depth| depth.parse().ok())
            .filter(|depth| *depth > 0)
            .ok_or_else(|| usage("--depth takes a number of steps from 1"))
    });
    let detail = Detail {
        depth: depth.transpose()?.unwrap_or(1),
        all: options.has("--all"),
    };
    let (checked, sources) = checked_with_sources(path)?;
    let Checked {
        snapshot,
        snapshot_id,
        ..
    } = checked;
    let graph = Graph::new(&snapshot);
    let targets = target::find(&snapshot, &graph, &texts).map_err(|why| fail(REFUSED, why))?;
    let names: BTreeSet<_> = targets
        .named
        .iter()
        .map(|entity| target::written(&entity.name))
        .collect();
    let report = Report {
        reach: Reach::new(&graph, &targets),
        words: sources
            .as_ref()
            .map(|sources| Words::new(&snapshot, sources, &names)),
        lost: unknown::lost(&snapshot),
        snapshot_id: &snapshot_id,
        graph: &graph,
        targets,
        detail,
    };
    let mut stdout = io::stdout().lock();
    written(write!(stdout, "{report}").and_then(|()| stdout.flush()))
}
