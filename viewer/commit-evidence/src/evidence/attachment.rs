use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use serde::Serialize;

use super::interval::Section;
use super::{Anchor, Cache, Context, LineCommit, Reason, Revisions, Side, TraceResult};
use crate::git::Git;
use crate::input::{Bundles, Inputs};
use crate::reference_sites::{self, ReferenceSection};
use crate::{OutputMode, Result};

pub const MAX_BYTES: usize = 64 * 1024 * 1024;

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Status {
    Attributed,
    Unavailable,
    Ambiguous,
}

pub(crate) fn entry_parts(
    result: TraceResult<Rc<Vec<LineCommit>>>,
) -> (Status, Option<Reason>, Rc<Vec<LineCommit>>) {
    match result {
        Ok(commits) => (Status::Attributed, None, commits),
        Err(
            reason @ (Reason::MultipleDefinitions
            | Reason::LineMappingAmbiguous
            | Reason::UnverifiedMovement),
        ) => (Status::Ambiguous, Some(reason), Rc::default()),
        Err(reason) => (Status::Unavailable, Some(reason), Rc::default()),
    }
}

#[derive(Serialize)]
struct Entry {
    side: Side,
    entity_key: String,
    anchor: Option<Anchor>,
    status: Status,
    reason: Option<Reason>,
    commits: Rc<Vec<LineCommit>>,
}

#[derive(Serialize)]
pub struct Attachment {
    format: &'static str,
    version: &'static str,
    object_format: &'static str,
    git_version: String,
    revisions: Revisions,
    history: &'static str,
    bundles: Bundles,
    interval_commits: Section,
    entries: Vec<Entry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reference_sites: Option<ReferenceSection>,
}

pub fn produce(
    inputs: Inputs,
    git: &mut Git,
    old: String,
    new: String,
    reference_limit: usize,
) -> Result<Attachment> {
    let revisions = Revisions { old, new };
    let interval = git.interval(&revisions.old, &revisions.new)?;
    if interval.is_none() && git.is_ancestor(&revisions.new, &revisions.old)? {
        return Err(format!(
            "reversed revisions: --new-rev {} is an ancestor of --old-rev {}",
            revisions.new, revisions.old
        )
        .into());
    }
    let ranks = BTreeMap::from_iter(interval.iter().flatten().map(|c| c.oid.clone()).zip(0..));
    let mut ctx = Context {
        git,
        revisions: &revisions,
        interval,
        ranks,
        renames: BTreeSet::new(),
        rename_coverage: BTreeSet::new(),
        cache: Cache::default(),
    };
    let anchors = inputs
        .targets
        .values()
        .filter_map(|target| target.as_ref().ok());
    let section = ctx.file_facts(anchors)?;
    let history = if ctx.interval.is_some() {
        "first-parent-interval"
    } else {
        "unsupported-interval"
    };
    let mut entries = Vec::with_capacity(inputs.targets.len());
    let mut traces = BTreeMap::new();
    let mut retained = serde_json::to_vec(&section)?.len();
    for ((side, key), anchor) in inputs.targets {
        let model = match side {
            Side::Old => &inputs.old,
            Side::New => &inputs.new,
        };
        let (anchor, evidence) = match anchor {
            Ok(mut anchor) => {
                let evidence = ctx.trace(side, &mut anchor, model, &mut traces);
                (Some(anchor), evidence)
            }
            Err(reason) => (None, Err(reason)),
        };
        let (status, reason, commits) = entry_parts(evidence);
        let entry = Entry {
            side,
            entity_key: key,
            anchor,
            status,
            reason,
            commits,
        };
        retained += serde_json::to_vec(&entry)?.len() + 1;
        if retained >= MAX_BYTES {
            return Err("attachment exceeds the 64 MiB output limit".into());
        }
        entries.push(entry);
    }
    eprintln!(
        "gosanja-commit-evidence: interval_commits={} entries={} unique_traces={} git_calls={} cache_hits={} input_bytes={}",
        ctx.ranks.len(),
        entries.len(),
        traces.len(),
        ctx.git.calls,
        ctx.cache.hits,
        inputs.bytes,
    );
    let reference_sites = inputs
        .references
        .as_ref()
        .map(|references| {
            reference_sites::build(
                &mut ctx,
                &section,
                references,
                [&inputs.old, &inputs.new],
                reference_limit.min(MAX_BYTES.saturating_sub(retained + 4096)),
                inputs.mode == OutputMode::ReferenceSiteCounts,
            )
        })
        .transpose()?;
    Ok(Attachment {
        format: "gosanja-commit-evidence",
        version: match inputs.mode {
            OutputMode::Definitions => "1.0",
            OutputMode::ReferenceSites => "1.1",
            OutputMode::ReferenceSiteCounts => "1.2",
        },
        object_format: ctx.git.object_format,
        git_version: ctx.git.version.clone(),
        revisions,
        history,
        bundles: inputs.bundles,
        interval_commits: section,
        entries,
        reference_sites,
    })
}
