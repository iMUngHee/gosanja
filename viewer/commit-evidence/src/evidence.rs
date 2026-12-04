use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use gosanja_schema::position::Range;
use gosanja_viewer_model::{SnapshotModel, SourceError};
use serde::Serialize;

use crate::git::{self, Commit as GitCommit, Git};
use crate::input::{Bundles, Inputs};
use crate::patch::{self, Edit, Patch, Sign};
use crate::reference_sites::{self, ReferenceSection};
use crate::{OutputMode, Result};

pub const MAX_BYTES: usize = 64 * 1024 * 1024;
const SECTION_BYTES: usize = 24 * 1024 * 1024;
const COMMIT_CAP: usize = 4096;
const PATH_CAP: usize = 16_384;
const ALL_PATH_CAP: usize = 200_000;
const ENTRY_COMMIT_CAP: usize = 64;
const CACHE_BYTES: usize = 128 * 1024 * 1024;
const DEFINITION_PROJECTION_STEPS: usize = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Old,
    New,
}

#[derive(Debug, Serialize)]
pub struct Anchor {
    pub definition_key: String,
    pub path: String,
    pub name: Range,
    pub body: Option<Range>,
    pub file_bytes: u64,
    pub file_sha256: String,
    #[serde(rename = "anchor_scope")]
    pub scope: Option<AnchorScope>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AnchorScope {
    Definition,
    WholeFile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    NoDefinition,
    MultipleDefinitions,
    FileMissing,
    SourceMismatch,
    RangeInvalid,
    UnsupportedHistory,
    TraceFailed,
    TraceLimit,
    NoLineChanges,
    LineMappingAmbiguous,
    GitOutputInvalid,
    UnsupportedRange,
    UnverifiedMovement,
    PathCoverageIncomplete,
    EntryLimit,
    ByteLimit,
}

impl From<git::Error> for Reason {
    fn from(error: git::Error) -> Self {
        match error {
            git::Error::Read => Self::TraceFailed,
            git::Error::Limit => Self::TraceLimit,
            git::Error::Malformed => Self::GitOutputInvalid,
            git::Error::PathMismatch => Self::LineMappingAmbiguous,
        }
    }
}

pub(super) type TraceResult<T> = std::result::Result<T, Reason>;
type EditRecords = Vec<(usize, BTreeSet<(Sign, u32)>)>;

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Status {
    Attributed,
    Unavailable,
    Ambiguous,
}

pub(super) fn entry_parts(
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

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Method {
    LineHistory,
    ReverseBlameDeletion,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum FileScope {
    Narrow,
    Broad,
    WholeFile,
    Unknown,
}

#[derive(Serialize)]
pub(super) struct LineCommit {
    oid: String,
    subject: String,
    added: usize,
    removed: usize,
    methods: [Method; 1],
    file_scope: FileScope,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Coverage {
    Complete,
    Truncated,
    Unavailable,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
enum SectionReason {
    ByteLimit,
    CommitLimit,
    GitReadFailed,
    GitOutputInvalid,
    PathLimit,
    PathUnrepresentable,
    UnsupportedInterval,
}

#[derive(Serialize)]
pub(super) struct PathChange {
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    added: Option<u32>,
    removed: Option<u32>,
    pub binary: bool,
}

#[derive(Serialize)]
pub(super) struct FileCommit {
    oid: String,
    subject: String,
    path_coverage: Coverage,
    pub paths: Vec<PathChange>,
}

#[derive(Serialize)]
pub(super) struct Section {
    pub coverage: Coverage,
    reasons: BTreeSet<SectionReason>,
    pub items: Vec<FileCommit>,
}

#[derive(Serialize)]
pub(super) struct Revisions {
    pub old: String,
    pub new: String,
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

#[derive(Default)]
struct Cache {
    blob_ids: BTreeMap<(String, String), Option<String>>,
    blobs: BTreeMap<String, Rc<[u8]>>,
    patches: BTreeMap<(usize, String), (Rc<Patch>, usize)>,
    endpoints: BTreeMap<String, Rc<Patch>>,
    definition_paths: BTreeMap<String, Vec<usize>>,
    unlisted_path_ranks: Vec<usize>,
    subjects: BTreeMap<usize, String>,
    bytes: usize,
    hits: usize,
}

pub(super) struct Context<'a> {
    pub git: &'a mut Git,
    pub revisions: &'a Revisions,
    interval: Option<Vec<GitCommit>>,
    ranks: BTreeMap<String, usize>,
    renames: BTreeSet<(usize, String)>,
    rename_coverage: BTreeSet<usize>,
    cache: Cache,
}

type TraceKey = (Side, String, u32, u32);
type Traces = BTreeMap<TraceKey, TraceResult<Rc<Vec<LineCommit>>>>;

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

impl Context<'_> {
    pub(super) fn has_interval(&self) -> bool {
        self.interval.is_some()
    }

    fn file_facts<'a>(&mut self, anchors: impl Iterator<Item = &'a Anchor>) -> Result<Section> {
        let mut section = Section {
            coverage: Coverage::Complete,
            reasons: BTreeSet::new(),
            items: vec![],
        };
        let Some(interval) = self.interval.as_ref() else {
            section.coverage = Coverage::Unavailable;
            section.reasons.insert(SectionReason::UnsupportedInterval);
            return Ok(section);
        };
        let count = interval.len();
        if count > COMMIT_CAP {
            section.reasons.insert(SectionReason::CommitLimit);
        }
        let mut bytes = 256;
        let mut total_paths = 0;
        for rank in 0..count.min(COMMIT_CAP) {
            let commit = &self.interval.as_ref().expect("supported interval")[rank];
            let oid = commit.oid.clone();
            let changes = self.git.file_changes(&commit.parent, &oid);
            let subject = self.subject(rank);
            let mut item = FileCommit {
                oid,
                subject,
                path_coverage: Coverage::Complete,
                paths: vec![],
            };
            let size = serde_json::to_vec(&item)?.len() + 3;
            if bytes + size > SECTION_BYTES {
                section.reasons.insert(SectionReason::ByteLimit);
                break;
            }
            bytes += size;
            let changes = path_changes(changes, &mut item, &mut section.reasons);
            for change in changes {
                if item.paths.len() == PATH_CAP || total_paths == ALL_PATH_CAP {
                    if item.path_coverage == Coverage::Complete {
                        item.path_coverage = Coverage::Truncated;
                    }
                    section.reasons.insert(SectionReason::PathLimit);
                    break;
                }
                let path = PathChange {
                    old_path: change.old,
                    new_path: change.new,
                    added: change.added,
                    removed: change.removed,
                    binary: change.added.is_none(),
                };
                let size = serde_json::to_vec(&path)?.len() + 1;
                if bytes + size > SECTION_BYTES {
                    if item.path_coverage == Coverage::Complete {
                        item.path_coverage = Coverage::Truncated;
                    }
                    section.reasons.insert(SectionReason::ByteLimit);
                    break;
                }
                bytes += size;
                total_paths += 1;
                item.paths.push(path);
            }
            if item.path_coverage == Coverage::Complete {
                self.rename_coverage.insert(rank);
                for path in &item.paths {
                    if let (Some(old), Some(new)) = (&path.old_path, &path.new_path)
                        && old != new
                    {
                        self.renames.insert((rank, old.clone()));
                        self.renames.insert((rank, new.clone()));
                    }
                }
            }
            section.items.push(item);
        }
        section.coverage = if section
            .items
            .iter()
            .any(|item| item.path_coverage == Coverage::Unavailable)
        {
            Coverage::Unavailable
        } else if section.reasons.is_empty() {
            Coverage::Complete
        } else {
            Coverage::Truncated
        };
        self.index_definition_paths(&section, anchors);
        Ok(section)
    }

    fn index_definition_paths<'a>(
        &mut self,
        section: &Section,
        anchors: impl Iterator<Item = &'a Anchor>,
    ) {
        for anchor in anchors {
            self.cache
                .definition_paths
                .entry(anchor.path.clone())
                .or_default();
        }
        for (rank, commit) in section.items.iter().enumerate() {
            if commit.path_coverage != Coverage::Complete {
                continue;
            }
            for change in &commit.paths {
                for path in [change.old_path.as_deref(), change.new_path.as_deref()]
                    .into_iter()
                    .flatten()
                {
                    if let Some(ranks) = self.cache.definition_paths.get_mut(path)
                        && ranks.last() != Some(&rank)
                    {
                        ranks.push(rank);
                    }
                }
            }
        }
        self.cache.unlisted_path_ranks = (0..self.ranks.len())
            .filter(|rank| !self.rename_coverage.contains(rank))
            .collect();
    }

    fn subject(&mut self, rank: usize) -> String {
        self.cache
            .subjects
            .entry(rank)
            .or_insert_with(|| {
                let commit = &self.interval.as_ref().expect("supported interval")[rank];
                self.git.subject(&commit.oid)
            })
            .clone()
    }

    pub(super) fn blob(
        &mut self,
        revision: &str,
        path: &str,
    ) -> std::result::Result<Option<Rc<[u8]>>, git::Error> {
        let key = (revision.to_owned(), path.to_owned());
        let id = if let Some(id) = self.cache.blob_ids.get(&key) {
            id.clone()
        } else {
            let id = self.git.blob_id(revision, path)?;
            if self.cache.blob_ids.len() < 16384 {
                self.cache.blob_ids.insert(key, id.clone());
            }
            id
        };
        let Some(id) = id else { return Ok(None) };
        if let Some(bytes) = self.cache.blobs.get(&id) {
            self.cache.hits += 1;
            return Ok(Some(Rc::clone(bytes)));
        }
        let bytes: Rc<[u8]> = self.git.blob(&id)?.into();
        if self.cache.bytes + bytes.len() <= CACHE_BYTES {
            self.cache.bytes += bytes.len();
            self.cache.blobs.insert(id, Rc::clone(&bytes));
        }
        Ok(Some(bytes))
    }

    pub(super) fn full_patch(&mut self, rank: usize, path: &str) -> TraceResult<Rc<Patch>> {
        let key = (rank, path.to_owned());
        if self.renames.contains(&key) {
            return Err(Reason::LineMappingAmbiguous);
        }
        if !self.rename_coverage.contains(&rank) && !self.cache.patches.contains_key(&key) {
            let commit = &self.interval.as_ref().expect("supported interval")[rank];
            let (paths, unrepresentable) = self.git.file_changes(&commit.parent, &commit.oid)?;
            if unrepresentable
                || paths.iter().any(|change| {
                    let (old, new) = (change.old.as_deref(), change.new.as_deref());
                    old.is_some() && new.is_some() && old != new && [old, new].contains(&Some(path))
                })
            {
                return Err(Reason::LineMappingAmbiguous);
            }
        }
        let diff = self.parent_patch(rank, path)?;
        if !diff.is_qualified() {
            let commit = &self.interval.as_ref().expect("supported interval")[rank];
            let (parent, oid) = (commit.parent.clone(), commit.oid.clone());
            self.qualify_patch(&diff, &parent, &oid, path)?;
            if let Some((_, size)) = self.cache.patches.get_mut(&key) {
                let additional = diff.ambiguity_bytes();
                if self.cache.bytes + additional <= CACHE_BYTES {
                    self.cache.bytes += additional;
                    *size += additional;
                } else {
                    self.cache.bytes -= *size;
                    self.cache.patches.remove(&key);
                }
            }
        }
        Ok(diff)
    }

    pub(super) fn endpoint_patch(&mut self, path: &str) -> TraceResult<Rc<Patch>> {
        if let Some(patch) = self.cache.endpoints.get(path) {
            return Ok(Rc::clone(patch));
        }
        let (old, new) = (&self.revisions.old, &self.revisions.new);
        let bytes = self.git.patch(old, new, path, git::PatchAlignment::Myers)?;
        let diff = Rc::new(patch::parse(&bytes, path)?);
        self.qualify_patch(&diff, old, new, path)?;
        let size = patch_cache_size(&diff, bytes.len());
        if self.cache.bytes + size <= CACHE_BYTES {
            self.cache.bytes += size;
            self.cache
                .endpoints
                .insert(path.to_owned(), Rc::clone(&diff));
        }
        Ok(diff)
    }

    fn qualify_patch(&mut self, diff: &Patch, old: &str, new: &str, path: &str) -> TraceResult<()> {
        use git::PatchAlignment::{IndentedHistogram, IndentedMyers, Myers};

        if diff.hunks.is_empty() {
            return Ok(diff.qualify(&[], &[], &[])?);
        }
        let alternates = [
            (old, new, IndentedMyers, false),
            (old, new, IndentedHistogram, false),
            (new, old, Myers, true),
            (new, old, IndentedMyers, true),
            (new, old, IndentedHistogram, true),
        ];
        let mut aligned = Vec::with_capacity(alternates.len());
        for (parent, child, alignment, reverse) in alternates {
            let bytes = self.git.patch(parent, child, path, alignment)?;
            aligned.push(patch::parse(&bytes, path)?.into_alignment(reverse));
        }
        let old = self.blob(old, path)?;
        let new = self.blob(new, path)?;
        Ok(diff.qualify(
            &aligned,
            old.as_deref().unwrap_or(b""),
            new.as_deref().unwrap_or(b""),
        )?)
    }

    pub(super) fn parent_patch(&mut self, rank: usize, path: &str) -> TraceResult<Rc<Patch>> {
        let key = (rank, path.to_owned());
        if let Some((patch, _)) = self.cache.patches.get(&key) {
            self.cache.hits += 1;
            return Ok(Rc::clone(patch));
        }
        let commit = &self.interval.as_ref().expect("supported interval")[rank];
        let bytes = self.git.patch(
            &commit.parent,
            &commit.oid,
            path,
            git::PatchAlignment::Myers,
        )?;
        let parsed = Rc::new(patch::parse(&bytes, path)?);
        let size = patch_cache_size(&parsed, bytes.len());
        if self.cache.bytes + size <= CACHE_BYTES {
            self.cache.bytes += size;
            self.cache.patches.insert(key, (Rc::clone(&parsed), size));
        }
        Ok(parsed)
    }

    fn trace(
        &mut self,
        side: Side,
        anchor: &mut Anchor,
        model: &SnapshotModel,
        traces: &mut Traces,
    ) -> TraceResult<Rc<Vec<LineCommit>>> {
        self.interval.as_ref().ok_or(Reason::UnsupportedHistory)?;
        let revision = match side {
            Side::Old => &self.revisions.old,
            Side::New => &self.revisions.new,
        };
        let bytes = self
            .blob(revision, &anchor.path)?
            .ok_or(Reason::FileMissing)?;
        let source = model.source(&anchor.path, &bytes).map_err(source_reason)?;
        if bytes.contains(&0) {
            return Err(Reason::RangeInvalid);
        }
        let name = source
            .range(anchor.name)
            .map_err(|_| Reason::RangeInvalid)?;
        let body = anchor
            .body
            .map(|body| source.range(body))
            .transpose()
            .map_err(|_| Reason::RangeInvalid)?;
        let whole_file = [Some(name), body]
            .into_iter()
            .flatten()
            .any(|range| range.start.offset == 0 && range.end.offset == bytes.len());
        anchor.scope = Some(if whole_file {
            AnchorScope::WholeFile
        } else {
            AnchorScope::Definition
        });
        let (first, last) = line_extent(anchor, &bytes)?;
        if self.ranks.is_empty() {
            return Err(Reason::NoLineChanges);
        }
        if last - first >= 100_000 {
            return Err(Reason::TraceLimit);
        }
        let key = (side, anchor.path.clone(), first, last);
        if let Some(trace) = traces.get(&key) {
            self.cache.hits += 1;
            return trace.clone();
        }
        let evidence = match side {
            Side::Old => self.old_lines(&anchor.path, first, last, &bytes),
            Side::New => self.new_lines(&anchor.path, first, last),
        }
        .map(Rc::new);
        traces.insert(key, evidence.clone());
        evidence
    }

    fn new_lines(&mut self, path: &str, first: u32, last: u32) -> TraceResult<Vec<LineCommit>> {
        if self
            .endpoint_patch(path)?
            .ambiguous(Sign::Added, first, last)
        {
            return Err(Reason::LineMappingAmbiguous);
        }
        self.qualify_definition_history(Sign::Added, path, first, last)?;
        let records = self.new_records(path, first, last)?;
        self.commits(path, records, Method::LineHistory)
    }

    pub(super) fn new_records(
        &mut self,
        path: &str,
        first: u32,
        last: u32,
    ) -> TraceResult<EditRecords> {
        let bytes =
            self.git
                .log_lines(&self.revisions.old, &self.revisions.new, path, first, last)?;
        let history = patch::history(self.git, &bytes, path)?;
        if history.len() > ENTRY_COMMIT_CAP {
            return Err(Reason::TraceLimit);
        }
        let mut records = Vec::new();
        let mut previous = None;
        for (oid, clipped) in history {
            let &rank = self.ranks.get(&oid).ok_or(Reason::LineMappingAmbiguous)?;
            if previous.is_some_and(|prev| prev >= rank) {
                return Err(Reason::LineMappingAmbiguous);
            }
            previous = Some(rank);
            let full = self.full_patch(rank, path)?;
            let edits: BTreeSet<_> = if clipped.hunks.is_empty() {
                if rank != 0
                    || !self.interval.as_ref().expect("supported interval")[rank].merge
                    || full.ambiguous_merge_range(first, last)
                {
                    return Err(Reason::LineMappingAmbiguous);
                }
                merge_edits(&full, first, last)?
            } else {
                verified_edits(&clipped, &full)?
            };
            if edits
                .iter()
                .any(|&(sign, line)| full.ambiguous(sign, line, line))
            {
                return Err(Reason::LineMappingAmbiguous);
            }
            if !edits.is_empty() {
                records.push((rank, edits));
            }
        }
        Ok(records)
    }

    fn old_lines(
        &mut self,
        path: &str,
        first: u32,
        last: u32,
        source: &[u8],
    ) -> TraceResult<Vec<LineCommit>> {
        if self
            .endpoint_patch(path)?
            .ambiguous(Sign::Removed, first, last)
        {
            return Err(Reason::LineMappingAmbiguous);
        }
        self.qualify_definition_history(Sign::Removed, path, first, last)?;
        let records = self.old_records(path, first, last, source)?;
        self.commits(path, records, Method::ReverseBlameDeletion)
    }

    fn qualify_definition_history(
        &mut self,
        sign: Sign,
        path: &str,
        first: u32,
        last: u32,
    ) -> TraceResult<()> {
        let mut ranks = self
            .cache
            .definition_paths
            .get(path)
            .cloned()
            .unwrap_or_default();
        ranks.extend_from_slice(&self.cache.unlisted_path_ranks);
        if !self.cache.unlisted_path_ranks.is_empty() {
            ranks.sort_unstable();
        }
        let mut remaining = DEFINITION_PROJECTION_STEPS;
        let mut ranges = Vec::from_iter(std::iter::once(first - 1..last));
        let mut sequence = ranks.into_iter();
        while let Some(rank) = match sign {
            Sign::Added => sequence.next(),
            Sign::Removed => sequence.next_back(),
        } {
            let diff = self.full_patch(rank, path)?;
            if ranges
                .iter()
                .any(|range| diff.ambiguous_definition_range(sign, range))
            {
                return Err(Reason::LineMappingAmbiguous);
            }
            ranges = diff.project_ranges(sign, &ranges, &mut remaining)?;
            if ranges.is_empty() {
                break;
            }
        }
        Ok(())
    }

    pub(super) fn old_records(
        &mut self,
        path: &str,
        first: u32,
        last: u32,
        source: &[u8],
    ) -> TraceResult<EditRecords> {
        let bytes =
            self.git
                .blame_lines(&self.revisions.old, &self.revisions.new, path, first, last)?;
        let history = patch::reverse(self.git, &bytes, path, first, last)?;
        let texts = git::lines(source).skip((first - 1) as usize);
        let mut records = BTreeMap::<_, BTreeSet<_>>::new();
        for (line, expected) in history.into_iter().zip(texts) {
            if line.text != expected {
                return Err(Reason::LineMappingAmbiguous);
            }
            let Some(successor) = &line.successor else {
                if line.last_oid != self.revisions.new {
                    return Err(Reason::LineMappingAmbiguous);
                }
                continue;
            };
            let &rank = self
                .ranks
                .get(successor)
                .ok_or(Reason::LineMappingAmbiguous)?;
            let full = self.full_patch(rank, path)?;
            let parent = &self.interval.as_ref().expect("supported interval")[rank].parent;
            let edit = qualified_deletion(parent, &full, &line)?;
            if full.ambiguous(edit.0, edit.1, edit.1) {
                return Err(Reason::LineMappingAmbiguous);
            }
            records.entry(rank).or_default().insert(edit);
            if records.len() > ENTRY_COMMIT_CAP {
                return Err(Reason::TraceLimit);
            }
        }
        Ok(records.into_iter().collect())
    }

    pub(super) fn commits(
        &mut self,
        path: &str,
        mut records: EditRecords,
        method: Method,
    ) -> TraceResult<Vec<LineCommit>> {
        if records.is_empty() {
            return Err(Reason::NoLineChanges);
        }
        records.sort_unstable_by_key(|(rank, edits)| (std::cmp::Reverse(edits.len()), *rank));
        records
            .into_iter()
            .map(|(rank, edits)| {
                let added = edits
                    .iter()
                    .filter(|(sign, _)| *sign == Sign::Added)
                    .count();
                let oid = self.interval.as_ref().expect("supported interval")[rank]
                    .oid
                    .clone();
                let full = self.full_patch(rank, path)?;
                Ok(LineCommit {
                    oid,
                    subject: self.subject(rank),
                    added,
                    removed: edits.len() - added,
                    methods: [method],
                    file_scope: self.scope(rank, path, &full),
                })
            })
            .collect()
    }

    fn scope(&mut self, rank: usize, path: &str, changes: &Patch) -> FileScope {
        let commit = &self.interval.as_ref().expect("supported interval")[rank];
        let (parent, oid) = (commit.parent.clone(), commit.oid.clone());
        let old = self.blob(&parent, path);
        let new = self.blob(&oid, path);
        match (old, new) {
            (Ok(Some(old)), Ok(Some(new))) => {
                let total = git::lines(&old).count() + git::lines(&new).count();
                if changes.hunks.iter().map(|h| h.edits.len()).sum::<usize>() >= total.div_ceil(2) {
                    FileScope::Broad
                } else {
                    FileScope::Narrow
                }
            }
            (Ok(None), Ok(Some(_))) | (Ok(Some(_)), Ok(None)) => FileScope::WholeFile,
            _ => FileScope::Unknown,
        }
    }
}

fn patch_cache_size(patch: &Patch, bytes: usize) -> usize {
    bytes
        + patch.ambiguity_bytes()
        + patch
            .hunks
            .iter()
            .map(|hunk| hunk.edits.len() * size_of::<Edit>() + size_of::<patch::Hunk>())
            .sum::<usize>()
}

pub(super) fn source_reason(error: SourceError) -> Reason {
    match error {
        SourceError::SizeMismatch | SourceError::DigestMismatch => Reason::SourceMismatch,
        SourceError::Limit => Reason::TraceLimit,
        SourceError::InvalidUtf8 => Reason::RangeInvalid,
        SourceError::MissingFile | SourceError::MissingDigest => Reason::FileMissing,
    }
}

fn line_extent(anchor: &Anchor, bytes: &[u8]) -> TraceResult<(u32, u32)> {
    let last_of = |range: Range| {
        range.0[2]
            .checked_add(u32::from(range.0[3] != 0))
            .ok_or(Reason::RangeInvalid)
    };
    let first = anchor.name.0[0]
        .checked_add(1)
        .ok_or(Reason::RangeInvalid)?;
    let last = first
        .max(last_of(anchor.name)?)
        .max(anchor.body.map(last_of).transpose()?.unwrap_or(0));
    if last as usize > git::lines(bytes).count() {
        return Err(Reason::RangeInvalid);
    }
    Ok((first, last))
}

fn verified_edits(clipped: &Patch, full: &Patch) -> TraceResult<BTreeSet<(Sign, u32)>> {
    // Git versions can clip the same child range with different edit boundaries.
    // Take line counts from the full patch once the child ranges correspond.
    let mut edits = BTreeSet::new();
    for hunk in &clipped.hunks {
        let start = hunk.new_start;
        let end = start + hunk.new_count;
        let first = full
            .hunks
            .partition_point(|candidate| candidate.new_start + candidate.new_count < start);
        let mut matched = false;
        for candidate in full.hunks[first..]
            .iter()
            .take_while(|candidate| candidate.new_start <= end)
        {
            let covers_line = |line| start <= line && line < end;
            let overlaps = if candidate.new_count > 0 {
                start.max(candidate.new_start) < end.min(candidate.new_start + candidate.new_count)
            } else {
                (start <= candidate.new_start && candidate.new_start < end.saturating_sub(1))
                    || (hunk.new_count == 0
                        && start == candidate.new_start
                        && hunk.old_start.max(candidate.old_start)
                            < (hunk.old_start + hunk.old_count)
                                .min(candidate.old_start + candidate.old_count))
            };
            if overlaps {
                matched = true;
                edits.extend(candidate.edits.iter().filter_map(|edit| {
                    (edit.sign == Sign::Removed || covers_line(edit.line))
                        .then_some((edit.sign, edit.line))
                }));
            }
        }
        if !matched {
            return Err(Reason::LineMappingAmbiguous);
        }
    }
    Ok(edits)
}

fn qualified_deletion(
    parent: &str,
    patch: &Patch,
    line: &patch::BlameLine,
) -> TraceResult<(Sign, u32)> {
    if parent != line.last_oid
        || !patch.hunks.iter().flat_map(|h| &h.edits).any(|edit| {
            edit.sign == Sign::Removed && edit.line == line.last_line && edit.text == line.text
        })
    {
        return Err(Reason::LineMappingAmbiguous);
    }
    Ok((Sign::Removed, line.last_line))
}

fn merge_edits(full: &Patch, first: u32, last: u32) -> TraceResult<BTreeSet<(Sign, u32)>> {
    let mut matching = full.hunks.iter().filter(|h| {
        if h.new_count == 0 {
            h.new_start >= first && h.new_start < last
        } else {
            h.new_start <= last && h.new_start + h.new_count > first
        }
    });
    let Some(hunk) = matching.next() else {
        return Ok(BTreeSet::new());
    };
    if matching.next().is_some()
        || hunk
            .edits
            .iter()
            .any(|edit| edit.sign == Sign::Added && !(first..=last).contains(&edit.line))
    {
        return Err(Reason::LineMappingAmbiguous);
    }
    Ok(hunk
        .edits
        .iter()
        .map(|edit| (edit.sign, edit.line))
        .collect())
}

fn path_changes(
    result: std::result::Result<(Vec<git::FileChange>, bool), git::Error>,
    item: &mut FileCommit,
    reasons: &mut BTreeSet<SectionReason>,
) -> Vec<git::FileChange> {
    match result {
        Ok((changes, unrepresentable)) => {
            if unrepresentable {
                item.path_coverage = Coverage::Unavailable;
                reasons.insert(SectionReason::PathUnrepresentable);
            }
            changes
        }
        Err(git::Error::Limit) => {
            item.path_coverage = Coverage::Truncated;
            reasons.insert(SectionReason::ByteLimit);
            vec![]
        }
        Err(git::Error::Malformed | git::Error::PathMismatch) => {
            item.path_coverage = Coverage::Unavailable;
            reasons.insert(SectionReason::GitOutputInvalid);
            vec![]
        }
        Err(git::Error::Read) => {
            item.path_coverage = Coverage::Unavailable;
            reasons.insert(SectionReason::GitReadFailed);
            vec![]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decoded(body: &[u8]) -> Patch {
        let head = b"diff --git a/file b/file\n--- a/file\n+++ b/file\n";
        patch::parse(&[head.as_slice(), body].concat(), "file").unwrap()
    }

    #[test]
    fn merge_hunk_at_range_edges_needs_unique_correspondence() {
        let deletion = decoded(b"@@ -6 +5,0 @@\n-removed\n");
        assert_eq!(
            merge_edits(&deletion, 5, 7).unwrap(),
            BTreeSet::from([(Sign::Removed, 6)])
        );
        assert!(merge_edits(&deletion, 5, 5).unwrap().is_empty());
        assert!(merge_edits(&deletion, 6, 8).unwrap().is_empty());

        let shifted = decoded(b"@@ -9 +5 @@\n-before\n+after\n");
        assert_eq!(
            merge_edits(&shifted, 5, 5).unwrap(),
            BTreeSet::from([(Sign::Added, 5), (Sign::Removed, 9)])
        );

        let replacement = decoded(b"@@ -4 +4,2 @@\n-before\n+after\n+extra\n");
        assert!(merge_edits(&replacement, 6, 8).unwrap().is_empty());
        assert!(matches!(
            merge_edits(&replacement, 5, 5),
            Err(Reason::LineMappingAmbiguous)
        ));

        let several = decoded(b"@@ -4 +4 @@\n-first\n+one\n@@ -6 +6 @@\n-second\n+two\n");
        assert!(matches!(
            merge_edits(&several, 4, 7),
            Err(Reason::LineMappingAmbiguous)
        ));
        assert_eq!(
            merge_edits(&several, 6, 7).unwrap(),
            BTreeSet::from([(Sign::Added, 6), (Sign::Removed, 6)])
        );
    }

    #[test]
    fn trace_projection_counts_only_full_patch_edits() {
        let full =
            decoded(b"@@ -17,3 +17,4 @@\n-one\n-two\n-three\n+first\n+second\n+third\n+fourth\n");
        let with_removals = decoded(b"@@ -17,3 +19,1 @@\n-one\n-two\n-three\n+third\n");
        let without_removals = decoded(b"@@ -20,0 +19,1 @@\n+third\n");
        let elsewhere = decoded(b"@@ -31 +31 @@\n-unrelated\n+unrelated change\n");
        let edits = BTreeSet::from([
            (Sign::Added, 19),
            (Sign::Removed, 17),
            (Sign::Removed, 18),
            (Sign::Removed, 19),
        ]);
        assert_eq!(verified_edits(&with_removals, &full).unwrap(), edits);
        assert_eq!(verified_edits(&without_removals, &full).unwrap(), edits);
        assert!(matches!(
            verified_edits(&elsewhere, &full),
            Err(Reason::LineMappingAmbiguous)
        ));
    }

    #[test]
    fn trace_projection_requires_deletion_inside_range_or_at_its_exact_gap() {
        let full = decoded(b"@@ -2 +2 @@\n-before\n+after\n@@ -6,3 +5,0 @@\n-one\n-two\n-three\n@@ -12 +9 @@\n-unrelated\n+unrelated change\n");
        let through_gap = decoded(b"@@ -5,5 +5,2 @@\n before\n-one\n-two\n-three\n after\n");
        let exact_gap = decoded(b"@@ -7 +5,0 @@\n-two\n");
        let expected = BTreeSet::from([(Sign::Removed, 6), (Sign::Removed, 7), (Sign::Removed, 8)]);
        assert_eq!(verified_edits(&through_gap, &full).unwrap(), expected);
        assert_eq!(verified_edits(&exact_gap, &full).unwrap(), expected);

        for trace in [
            b"@@ -5 +5 @@\n-before\n+before\n".as_slice(),
            b"@@ -9 +6 @@\n-after\n+after\n",
            b"@@ -9 +5,0 @@\n-after\n",
            b"@@ -7 +4,0 @@\n-two\n",
            b"@@ -2 +2,0 @@\n-before\n",
        ] {
            assert!(matches!(
                verified_edits(&decoded(trace), &full),
                Err(Reason::LineMappingAmbiguous)
            ));
        }
    }

    #[test]
    fn reverse_blame_requires_a_direct_parent_and_an_exact_removal() {
        let full = decoded(b"@@ -6 +5,0 @@\n-removed\n");
        let mut line = patch::BlameLine {
            last_oid: "previous".to_owned(),
            last_line: 6,
            successor: Some("current".to_owned()),
            text: b"removed".to_vec(),
        };
        assert_eq!(
            qualified_deletion("previous", &full, &line).unwrap(),
            (Sign::Removed, 6)
        );
        assert!(matches!(
            qualified_deletion("too recent", &full, &line),
            Err(Reason::LineMappingAmbiguous)
        ));
        assert!(matches!(
            qualified_deletion("previous", &Patch::default(), &line),
            Err(Reason::LineMappingAmbiguous)
        ));
        line.text = b"a different line".to_vec();
        assert!(matches!(
            qualified_deletion("previous", &full, &line),
            Err(Reason::LineMappingAmbiguous)
        ));
    }
}
