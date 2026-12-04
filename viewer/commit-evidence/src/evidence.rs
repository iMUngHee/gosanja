use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use gosanja_schema::position::Range;
use gosanja_viewer_model::{SnapshotModel, SourceError};
use serde::Serialize;

use crate::Result;
use crate::git::{self, Commit as GitCommit, Git};
use crate::input::{Bundles, Inputs};
use crate::patch::{self, Edit, Patch, Sign};

pub const MAX_BYTES: usize = 64 * 1024 * 1024;
const SECTION_BYTES: usize = 24 * 1024 * 1024;
const COMMIT_CAP: usize = 4096;
const PATH_CAP: usize = 16_384;
const ALL_PATH_CAP: usize = 200_000;
const ENTRY_COMMIT_CAP: usize = 64;
const CACHE_BYTES: usize = 128 * 1024 * 1024;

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
}

#[derive(Debug, Clone, Copy, Serialize)]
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
}

impl From<git::Error> for Reason {
    fn from(error: git::Error) -> Self {
        match error {
            git::Error::Read => Self::TraceFailed,
            git::Error::Limit => Self::TraceLimit,
            git::Error::Malformed => Self::LineMappingAmbiguous,
        }
    }
}

type TraceResult<T> = std::result::Result<T, Reason>;

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Attributed,
    Unavailable,
    Ambiguous,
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
enum Method {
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
struct LineCommit {
    oid: String,
    subject: String,
    added: usize,
    removed: usize,
    methods: [Method; 1],
    file_scope: FileScope,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Coverage {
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
    PathLimit,
    PathUnrepresentable,
    UnsupportedInterval,
}

#[derive(Serialize)]
struct PathChange {
    old_path: Option<String>,
    new_path: Option<String>,
    added: Option<u32>,
    removed: Option<u32>,
    binary: bool,
}

#[derive(Serialize)]
struct FileCommit {
    oid: String,
    subject: String,
    path_coverage: Coverage,
    paths: Vec<PathChange>,
}

#[derive(Serialize)]
struct Section {
    coverage: Coverage,
    reasons: BTreeSet<SectionReason>,
    items: Vec<FileCommit>,
}

#[derive(Serialize)]
struct Revisions {
    old: String,
    new: String,
}

#[derive(Serialize)]
pub struct Attachment {
    format: &'static str,
    version: &'static str,
    object_format: &'static str,
    revisions: Revisions,
    history: &'static str,
    bundles: Bundles,
    interval_commits: Section,
    entries: Vec<Entry>,
}

#[derive(Default)]
struct Cache {
    blob_ids: BTreeMap<(String, String), Option<String>>,
    blobs: BTreeMap<String, Rc<[u8]>>,
    patches: BTreeMap<(usize, String), Rc<Patch>>,
    subjects: BTreeMap<usize, String>,
    bytes: usize,
    hits: usize,
}

struct Context<'a> {
    git: &'a mut Git,
    revisions: &'a Revisions,
    interval: Option<Vec<GitCommit>>,
    ranks: BTreeMap<String, usize>,
    renames: BTreeSet<(usize, String)>,
    rename_coverage: BTreeSet<usize>,
    cache: Cache,
}

type TraceKey = (Side, String, u32, u32);
type Traces = BTreeMap<TraceKey, TraceResult<Rc<Vec<LineCommit>>>>;

pub fn produce(inputs: Inputs, git: &mut Git, old: String, new: String) -> Result<Attachment> {
    let revisions = Revisions { old, new };
    let interval = git.interval(&revisions.old, &revisions.new)?;
    let ranks = interval
        .iter()
        .flatten()
        .enumerate()
        .map(|(i, c)| (c.oid.clone(), i))
        .collect();
    let mut ctx = Context {
        git,
        revisions: &revisions,
        interval,
        ranks,
        renames: BTreeSet::new(),
        rename_coverage: BTreeSet::new(),
        cache: Cache::default(),
    };
    let section = ctx.file_facts()?;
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
            Ok(anchor) => {
                let evidence = ctx.trace(side, &anchor, model, &mut traces);
                (Some(anchor), evidence)
            }
            Err(reason) => (None, Err(reason)),
        };
        let (status, reason, commits) = match evidence {
            Ok(commits) => (Status::Attributed, None, commits),
            Err(reason @ (Reason::MultipleDefinitions | Reason::LineMappingAmbiguous)) => {
                (Status::Ambiguous, Some(reason), Rc::default())
            }
            Err(reason) => (Status::Unavailable, Some(reason), Rc::default()),
        };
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
    Ok(Attachment {
        format: "gosanja-commit-evidence",
        version: "1.0",
        object_format: ctx.git.object_format,
        revisions,
        history,
        bundles: inputs.bundles,
        interval_commits: section,
        entries,
    })
}

impl Context<'_> {
    fn file_facts(&mut self) -> Result<Section> {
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
        Ok(section)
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

    fn blob(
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

    fn full_patch(&mut self, rank: usize, path: &str) -> TraceResult<Rc<Patch>> {
        let key = (rank, path.to_owned());
        if let Some(patch) = self.cache.patches.get(&key) {
            self.cache.hits += 1;
            return Ok(Rc::clone(patch));
        }
        let commit = &self.interval.as_ref().expect("supported interval")[rank];
        if self.renames.contains(&key) {
            return Err(Reason::LineMappingAmbiguous);
        }
        if !self.rename_coverage.contains(&rank) {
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
        let bytes = self.git.patch(&commit.parent, &commit.oid, path)?;
        let parsed = Rc::new(patch::parse(&bytes, path)?);
        let size = bytes.len()
            + parsed
                .hunks
                .iter()
                .map(|h| h.edits.len() * size_of::<Edit>())
                .sum::<usize>();
        if self.cache.bytes + size <= CACHE_BYTES {
            self.cache.bytes += size;
            self.cache.patches.insert(key, Rc::clone(&parsed));
        }
        Ok(parsed)
    }

    fn trace(
        &mut self,
        side: Side,
        anchor: &Anchor,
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
        let source = model
            .source(&anchor.path, &bytes)
            .map_err(|error| match error {
                SourceError::SizeMismatch | SourceError::DigestMismatch => Reason::SourceMismatch,
                SourceError::Limit => Reason::TraceLimit,
                SourceError::InvalidUtf8 => Reason::RangeInvalid,
                SourceError::MissingFile | SourceError::MissingDigest => Reason::FileMissing,
            })?;
        if bytes.contains(&0) {
            return Err(Reason::RangeInvalid);
        }
        source
            .range(anchor.name)
            .map_err(|_| Reason::RangeInvalid)?;
        if let Some(body) = anchor.body {
            source.range(body).map_err(|_| Reason::RangeInvalid)?;
        }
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
                if rank != 0 || !self.interval.as_ref().expect("supported interval")[rank].merge {
                    return Err(Reason::LineMappingAmbiguous);
                }
                merge_edits(&full, first, last)?
            } else {
                verified_edits(&clipped, &full)?
            };
            if !edits.is_empty() {
                records.push((rank, edits));
            }
        }
        self.commits(path, records, Method::LineHistory)
    }

    fn old_lines(
        &mut self,
        path: &str,
        first: u32,
        last: u32,
        source: &[u8],
    ) -> TraceResult<Vec<LineCommit>> {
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
            let Some(successor) = line.successor else {
                if line.last_oid != self.revisions.new {
                    return Err(Reason::LineMappingAmbiguous);
                }
                continue;
            };
            let &rank = self
                .ranks
                .get(&successor)
                .ok_or(Reason::LineMappingAmbiguous)?;
            if self.interval.as_ref().expect("supported interval")[rank].parent != line.last_oid {
                return Err(Reason::LineMappingAmbiguous);
            }
            let full = self.full_patch(rank, path)?;
            if !full.hunks.iter().flat_map(|h| &h.edits).any(|edit| {
                edit.sign == Sign::Removed && edit.line == line.last_line && edit.text == line.text
            }) {
                return Err(Reason::LineMappingAmbiguous);
            }
            records
                .entry(rank)
                .or_default()
                .insert((Sign::Removed, line.last_line));
            if records.len() > ENTRY_COMMIT_CAP {
                return Err(Reason::TraceLimit);
            }
        }
        self.commits(
            path,
            records.into_iter().collect(),
            Method::ReverseBlameDeletion,
        )
    }

    fn commits(
        &mut self,
        path: &str,
        mut records: Vec<(usize, BTreeSet<(Sign, u32)>)>,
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
    let all: BTreeMap<_, _> = full
        .hunks
        .iter()
        .flat_map(|h| &h.edits)
        .map(|edit| ((edit.sign, edit.line), edit))
        .collect();
    let mut edits = BTreeSet::new();
    for edit in clipped.hunks.iter().flat_map(|h| &h.edits) {
        let key = (edit.sign, edit.line);
        if all.get(&key).copied() != Some(edit) {
            return Err(Reason::LineMappingAmbiguous);
        }
        edits.insert(key);
    }
    Ok(edits)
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
        Err(_) => {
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
    fn clipped_lines_must_match_parent_patch_coordinates_and_bytes() {
        let full = decoded(b"@@ -5 +5 @@\n-before\n+after\n");
        let good = decoded(b"@@ -4,3 +4,3 @@\n same\n-before\n+after\n last\n");
        let wrong_line = decoded(b"@@ -4 +4 @@\n-before\n+after\n");
        let wrong_bytes = decoded(b"@@ -5 +5 @@\n-before\n+unrelated\n");
        assert_eq!(
            verified_edits(&good, &full).unwrap(),
            BTreeSet::from([(Sign::Added, 5), (Sign::Removed, 5)])
        );
        assert!(matches!(
            verified_edits(&wrong_line, &full),
            Err(Reason::LineMappingAmbiguous)
        ));
        assert!(matches!(
            verified_edits(&wrong_bytes, &full),
            Err(Reason::LineMappingAmbiguous)
        ));
    }
}
