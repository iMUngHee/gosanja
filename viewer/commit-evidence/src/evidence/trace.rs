use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use gosanja_schema::position::Range;
use gosanja_viewer_model::{SnapshotModel, SourceError};
use serde::Serialize;

use super::{Anchor, AnchorScope, Context, Reason, Side, TraceResult};
use crate::git;
use crate::patch::{self, Edit, Patch, Sign};

const ENTRY_COMMIT_CAP: usize = 64;
const CACHE_BYTES: usize = 128 * 1024 * 1024;
const DEFINITION_PROJECTION_STEPS: usize = 1_000_000;

type EditRecords = Vec<(usize, BTreeSet<(Sign, u32)>)>;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Method {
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
pub(crate) struct LineCommit {
    oid: String,
    subject: String,
    added: usize,
    removed: usize,
    methods: [Method; 1],
    file_scope: FileScope,
}

type TraceKey = (Side, String, u32, u32);
type Traces = BTreeMap<TraceKey, TraceResult<Rc<Vec<LineCommit>>>>;

impl Context<'_> {
    pub(crate) fn blob(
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

    pub(crate) fn full_patch(&mut self, rank: usize, path: &str) -> TraceResult<Rc<Patch>> {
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

    pub(crate) fn endpoint_patch(&mut self, path: &str) -> TraceResult<Rc<Patch>> {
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

    pub(crate) fn parent_patch(&mut self, rank: usize, path: &str) -> TraceResult<Rc<Patch>> {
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

    pub(super) fn trace(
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

    pub(crate) fn new_records(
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

    pub(crate) fn old_records(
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

    pub(crate) fn commits(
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

pub(crate) fn source_reason(error: SourceError) -> Reason {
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

pub(super) fn verified_edits(clipped: &Patch, full: &Patch) -> TraceResult<BTreeSet<(Sign, u32)>> {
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

pub(super) fn qualified_deletion(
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

pub(super) fn merge_edits(
    full: &Patch,
    first: u32,
    last: u32,
) -> TraceResult<BTreeSet<(Sign, u32)>> {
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
