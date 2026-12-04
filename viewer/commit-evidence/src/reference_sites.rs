use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use gosanja_schema::position::{Range, Site};
use gosanja_schema::snapshot::Rel;
use gosanja_viewer_model::SnapshotModel;
use serde::{Deserialize, Serialize};

use crate::Result;
use crate::evidence::{
    Context, Coverage, LineCommit, Method, Reason, Section, Side, Status, TraceResult, entry_parts,
    source_reason,
};
use crate::git;
use crate::patch::{Edit, Patch, Sign};

const COMMANDS: usize = 8_000;
const ENTRIES: usize = 25_000;
const BYTES: usize = 16 * 1024 * 1024;
const FILE_PATCH_BYTES: usize = 32 * 1024 * 1024;

#[derive(Deserialize)]
pub(super) struct ReferenceRow {
    rel: Rel,
    from: String,
    to: String,
    #[serde(default)]
    roles: Option<Vec<String>>,
    #[serde(default)]
    sites: Option<Vec<Site>>,
}

impl ReferenceRow {
    fn identity(&self) -> (&str, &str, &[String]) {
        (
            &self.from,
            &self.to,
            self.roles.as_deref().unwrap_or_default(),
        )
    }
}

pub(super) type ReferenceRows = Vec<ReferenceRow>;

pub(super) fn read_rows(bytes: &[u8]) -> Result<ReferenceRows> {
    let mut rows = Vec::new();
    for bytes in git::lines(bytes) {
        let mut row: ReferenceRow = serde_json::from_slice(bytes)?;
        if row.rel == Rel::Ref {
            let roles = row.roles.get_or_insert_with(Vec::new);
            roles.sort_unstable();
            if roles.windows(2).any(|pair| pair[0] == pair[1])
                || row
                    .sites
                    .as_ref()
                    .is_some_and(|sites| sites.windows(2).any(|pair| pair[0] >= pair[1]))
            {
                return Err(
                    "snapshot ref row requires distinct roles and ordered distinct sites".into(),
                );
            }
            rows.push(row);
        }
    }
    rows.sort_unstable_by(|left, right| left.identity().cmp(&right.identity()));
    if rows
        .windows(2)
        .any(|pair| pair[0].identity() == pair[1].identity())
    {
        return Err("snapshot contains duplicate ref row identities".into());
    }
    Ok(rows)
}

#[derive(PartialEq, Eq, PartialOrd, Ord, Serialize)]
struct Key {
    side: Side,
    from: String,
    to: String,
    roles: Vec<String>,
    path: String,
    range: Range,
}

#[derive(Serialize)]
struct Entry {
    #[serde(flatten)]
    key: Key,
    status: Status,
    reason: Option<Reason>,
    commits: Rc<Vec<LineCommit>>,
}

#[derive(Default, Serialize)]
struct Counts {
    recorded: usize,
    unchanged: usize,
    attributed: usize,
    ambiguous: usize,
    unavailable: usize,
    omitted: usize,
}

#[derive(Serialize)]
pub(super) struct ReferenceSection {
    coverage: Coverage,
    counts: Counts,
    reasons: BTreeMap<Reason, usize>,
    git_calls: usize,
    items: Vec<Entry>,
}

impl ReferenceSection {
    fn new() -> Self {
        Self {
            coverage: Coverage::Complete,
            counts: Counts::default(),
            reasons: BTreeMap::new(),
            git_calls: 0,
            items: Vec::new(),
        }
    }

    fn omit(&mut self, reason: Reason, count: usize) {
        self.counts.omitted += count;
        *self.reasons.entry(reason).or_default() += count;
        if self.coverage == Coverage::Complete {
            self.coverage = Coverage::Truncated;
        }
    }

    fn retain(
        &mut self,
        key: Key,
        result: TraceResult<Rc<Vec<LineCommit>>>,
        remaining: &mut usize,
    ) -> Result<()> {
        let (status, reason, commits) = entry_parts(result);
        let item = Entry {
            key,
            status,
            reason,
            commits,
        };
        let bytes = serde_json::to_vec(&item)?.len() + 1;
        if bytes > *remaining {
            *remaining = 0;
            self.omit(Reason::ByteLimit, 1);
            return Ok(());
        }
        *remaining -= bytes;
        match item.status {
            Status::Attributed => self.counts.attributed += 1,
            Status::Ambiguous => self.counts.ambiguous += 1,
            Status::Unavailable => self.counts.unavailable += 1,
        }
        if let Some(reason) = reason {
            *self.reasons.entry(reason).or_default() += 1;
            if reason == Reason::TraceLimit && self.coverage == Coverage::Complete {
                self.coverage = Coverage::Truncated;
            }
        }
        self.items.push(item);
        Ok(())
    }
}

type Group<'a> = Vec<(&'a ReferenceRow, &'a Site)>;
type Proofs = BTreeMap<u32, TraceResult<Rc<Vec<LineCommit>>>>;

pub(super) fn build(
    context: &mut Context<'_>,
    history: &Section,
    rows: &[ReferenceRows; 2],
    models: [&SnapshotModel; 2],
    available_bytes: usize,
) -> Result<ReferenceSection> {
    let mut section = ReferenceSection::new();
    let mut groups: BTreeMap<(bool, Side, &str), Group<'_>> = BTreeMap::new();
    for (side, rows) in [Side::Old, Side::New].into_iter().zip(rows) {
        for row in rows {
            for (index, site) in row.sites.iter().flatten().enumerate() {
                section.counts.recorded += 1;
                let [line, start, end_line, end] = site.range().0;
                if line == end_line && start < end {
                    groups
                        .entry((index != 0, side, site.file()))
                        .or_default()
                        .push((row, site));
                } else {
                    section.omit(Reason::UnsupportedRange, 1);
                }
            }
        }
    }
    if history.coverage != Coverage::Complete {
        let reason = if context.has_interval() {
            Reason::PathCoverageIncomplete
        } else {
            Reason::UnsupportedHistory
        };
        section.coverage = Coverage::Unavailable;
        section.omit(reason, groups.values().map(Vec::len).sum());
        return Ok(section);
    }

    let indexed: BTreeSet<_> = groups.keys().map(|(_, _, path)| *path).collect();
    let mut changed: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    let mut text_paths = Vec::with_capacity(history.items.len());
    for (rank, commit) in history.items.iter().enumerate() {
        let mut paths = BTreeSet::new();
        let mut text = BTreeSet::new();
        for change in &commit.paths {
            for path in [change.old_path.as_deref(), change.new_path.as_deref()]
                .into_iter()
                .flatten()
            {
                if indexed.contains(path) {
                    paths.insert(path);
                }
                if !change.binary {
                    text.insert(path);
                }
            }
        }
        for path in paths {
            changed.entry(path).or_default().push(rank);
        }
        text_paths.push(text);
    }
    let calls_before = context.git.calls;
    context.git.limit_remaining_commands(COMMANDS);
    let mut measure = Measure {
        context,
        section: &mut section,
        remaining: available_bytes.min(BYTES).saturating_sub(1024),
        text_paths,
    };
    for ((_, side, path), sites) in groups {
        let Some(ranks) = changed.get(path) else {
            measure.section.counts.unchanged += sites.len();
            continue;
        };
        let model = models[usize::from(side == Side::New)];
        measure.file(side, path, &sites, ranks, model)?;
    }
    section.git_calls = context.git.calls - calls_before;
    section
        .items
        .sort_unstable_by(|left, right| left.key.cmp(&right.key));
    Ok(section)
}

struct Measure<'a, 'b, 'paths> {
    context: &'a mut Context<'b>,
    section: &'a mut ReferenceSection,
    remaining: usize,
    text_paths: Vec<BTreeSet<&'paths str>>,
}

struct FileHistory<'a> {
    path: &'a str,
    bytes: &'a [u8],
    lines: Vec<&'a str>,
    endpoint: Rc<Patch>,
    patches: Vec<(usize, Rc<Patch>)>,
}

impl Measure<'_, '_, '_> {
    fn limit(&self) -> Option<Reason> {
        if self.section.items.len() >= ENTRIES {
            Some(Reason::EntryLimit)
        } else if self.remaining == 0 {
            Some(Reason::ByteLimit)
        } else if self.context.git.command_budget_exhausted() {
            Some(Reason::TraceLimit)
        } else {
            None
        }
    }

    fn file(
        &mut self,
        side: Side,
        path: &str,
        sites: &Group<'_>,
        ranks: &[usize],
        model: &SnapshotModel,
    ) -> Result<()> {
        if let Some(reason) = self.limit() {
            self.section.omit(reason, sites.len());
            return Ok(());
        }
        let revisions = self.context.revisions;
        let revision = if side == Side::Old {
            &revisions.old
        } else {
            &revisions.new
        };
        let source = self
            .context
            .blob(revision, path)
            .map_err(Reason::from)
            .and_then(|bytes| bytes.ok_or(Reason::FileMissing));
        let prepared = (|| {
            let bytes = source.as_ref().map_err(|reason| *reason)?;
            let view = model.source(path, bytes).map_err(source_reason)?;
            if bytes.contains(&0) {
                return Err(Reason::RangeInvalid);
            }
            let endpoint = self.context.endpoint_patch(path)?;
            let mut patches = Vec::new();
            let mut patch_bytes = 0;
            for &rank in ranks {
                let diff = self.context.full_patch(rank, path)?;
                patch_bytes += diff.ambiguity_bytes();
                for hunk in &diff.hunks {
                    patch_bytes += size_of::<crate::patch::Hunk>();
                    patch_bytes += hunk
                        .edits
                        .iter()
                        .map(|edit| size_of::<Edit>() + edit.text.capacity())
                        .sum::<usize>();
                }
                if patch_bytes > FILE_PATCH_BYTES {
                    return Err(Reason::TraceLimit);
                }
                patches.push((rank, diff));
            }
            Ok(FileHistory {
                path,
                bytes,
                lines: view.text().split_terminator('\n').collect(),
                endpoint,
                patches,
            })
        })();
        let mut proofs = Proofs::new();
        for &(row, site) in sites {
            if let Some(reason) = self.limit() {
                self.section.omit(reason, 1);
                continue;
            }
            let range = site.range();
            let result = match &prepared {
                Ok(file) => {
                    let line = range.0[0].checked_add(1);
                    let Some(line) = line else {
                        self.section.omit(Reason::RangeInvalid, 1);
                        continue;
                    };
                    match qualified_project(&file.endpoint, side, line) {
                        Ok(Line::Mapped(_)) if (line as usize) <= file.lines.len() => {
                            self.section.counts.unchanged += 1;
                            continue;
                        }
                        Ok(Line::Edited(_)) => self.site(side, file, range, line, &mut proofs),
                        Ok(Line::Mapped(_)) => Err(Reason::RangeInvalid),
                        Err(reason) => Err(reason),
                    }
                }
                Err(reason) => Err(*reason),
            };
            if self.context.git.command_budget_exhausted()
                && matches!(result, Err(Reason::TraceLimit))
            {
                self.section.omit(Reason::TraceLimit, 1);
                continue;
            }
            let key = Key {
                side,
                from: row.from.clone(),
                to: row.to.clone(),
                roles: row.roles.clone().unwrap_or_default(),
                path: path.to_owned(),
                range,
            };
            self.section.retain(key, result, &mut self.remaining)?;
        }
        Ok(())
    }

    fn site(
        &mut self,
        side: Side,
        file: &FileHistory<'_>,
        range: Range,
        line: u32,
        proofs: &mut Proofs,
    ) -> TraceResult<Rc<Vec<LineCommit>>> {
        let text = file
            .lines
            .get((line - 1) as usize)
            .ok_or(Reason::RangeInvalid)?;
        let token = text
            .get(range.0[1] as usize..range.0[3] as usize)
            .ok_or(Reason::RangeInvalid)?;
        let (rank, edit) = edit_for_site(side, line, &file.patches)?;
        if edit.text != text.as_bytes() {
            return Err(Reason::LineMappingAmbiguous);
        }
        let opposite = if side == Side::Old {
            Sign::Added
        } else {
            Sign::Removed
        };
        if contains_edit(&file.endpoint, opposite, token, language(file.path)) {
            return Err(Reason::UnverifiedMovement);
        }
        for path in &self.text_paths[rank] {
            if !comparable_languages(file.path, path) {
                continue;
            }
            let patch = self.context.parent_patch(rank, path)?;
            if contains_edit(&patch, opposite, token, language(path)) {
                return Err(Reason::UnverifiedMovement);
            }
        }
        proofs
            .entry(line)
            .or_insert_with(|| {
                let path = file.path;
                let (records, method) = if side == Side::Old {
                    (
                        self.context.old_records(path, line, line, file.bytes)?,
                        Method::ReverseBlameDeletion,
                    )
                } else {
                    (
                        self.context.new_records(path, line, line)?,
                        Method::LineHistory,
                    )
                };
                let edit = (edit.sign, edit.line);
                if !records
                    .iter()
                    .any(|(candidate, edits)| *candidate == rank && edits.contains(&edit))
                {
                    return Err(Reason::LineMappingAmbiguous);
                }
                self.context
                    .commits(path, vec![(rank, BTreeSet::from([edit]))], method)
                    .map(Rc::new)
            })
            .clone()
    }
}

fn contains_edit(patch: &Patch, sign: Sign, token: &str, language: Option<Language>) -> bool {
    patch
        .hunks
        .iter()
        .flat_map(|hunk| &hunk.edits)
        .any(|edit| edit.sign == sign && contains_token(&edit.text, token, language))
}

fn contains_token(line: &[u8], token: &str, language: Option<Language>) -> bool {
    let text = std::str::from_utf8(line).ok();
    let is_identifier = |character: char| {
        character.is_alphanumeric()
            || character == '_'
            || (character == '$' && language == Some(Language::JavaScript))
    };
    let check_start = token.chars().next().is_some_and(is_identifier);
    let check_end = token.chars().next_back().is_some_and(is_identifier);
    line.windows(token.len()).enumerate().any(|(at, window)| {
        window == token.as_bytes()
            && text.is_none_or(|text| {
                let end = at + token.len();
                (!check_start || !text[..at].chars().next_back().is_some_and(is_identifier))
                    && (!check_end || !text[end..].chars().next().is_some_and(is_identifier))
            })
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Language {
    Rust,
    Go,
    JavaScript,
    DocumentationOrData,
}

fn language(path: &str) -> Option<Language> {
    match std::path::Path::new(path).extension()?.to_str()? {
        "rs" => Some(Language::Rust),
        "go" => Some(Language::Go),
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" => Some(Language::JavaScript),
        "md" | "rst" | "adoc" | "json" | "jsonl" | "toml" | "yaml" | "yml" => {
            Some(Language::DocumentationOrData)
        }
        _ => None,
    }
}

fn comparable_languages(source: &str, candidate: &str) -> bool {
    language(source)
        .zip(language(candidate))
        .is_none_or(|(left, right)| left == right)
}

enum Line<'a> {
    Edited(&'a Edit),
    Mapped(u32),
}

fn qualified_project(patch: &Patch, side: Side, line: u32) -> TraceResult<Line<'_>> {
    let sign = if side == Side::Old {
        Sign::Removed
    } else {
        Sign::Added
    };
    if patch.ambiguous(sign, line, line) {
        return Err(Reason::LineMappingAmbiguous);
    }
    project(patch, side, line).ok_or(Reason::LineMappingAmbiguous)
}

fn project(patch: &Patch, side: Side, line: u32) -> Option<Line<'_>> {
    let mut offset = 0;
    for hunk in &patch.hunks {
        let (start, count, other, other_count, sign) = match side {
            Side::Old => (
                hunk.old_start,
                hunk.old_count,
                hunk.new_start,
                hunk.new_count,
                Sign::Removed,
            ),
            Side::New => (
                hunk.new_start,
                hunk.new_count,
                hunk.old_start,
                hunk.old_count,
                Sign::Added,
            ),
        };
        if line < start || (count == 0 && line == start) {
            break;
        }
        if line < start + count {
            return hunk
                .edits
                .iter()
                .find(|edit| edit.sign == sign && edit.line == line)
                .map(Line::Edited);
        }
        offset = i64::from(other + other_count.saturating_sub(1))
            - i64::from(start + count.saturating_sub(1));
    }
    u32::try_from(i64::from(line) + offset)
        .ok()
        .filter(|&mapped| mapped != 0)
        .map(Line::Mapped)
}

fn edit_for_site(
    side: Side,
    mut line: u32,
    patches: &[(usize, Rc<Patch>)],
) -> TraceResult<(usize, &Edit)> {
    let mut sequence = patches.iter();
    while let Some((rank, patch)) = match side {
        Side::Old => sequence.next_back(),
        Side::New => sequence.next(),
    } {
        match qualified_project(patch, side, line)? {
            Line::Edited(edit) => return Ok((*rank, edit)),
            Line::Mapped(next) => line = next,
        }
    }
    Err(Reason::NoLineChanges)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch;

    #[test]
    fn movement_tokens_allow_overlaps_and_treat_dollar_by_language() {
        assert!(contains_token(b"ba-a-a", "a-a", None));
        assert!(contains_token(b"\xffbtest", "test", None));
        assert!(contains_token(b"$test", "test", Some(Language::Rust)));
        assert!(!contains_token(
            b"$test",
            "test",
            Some(Language::JavaScript)
        ));
    }

    #[test]
    fn exhausted_byte_allowance_counts_the_omitted_site() {
        let mut section = ReferenceSection::new();
        let key = Key {
            side: Side::Old,
            from: "caller".into(),
            to: "target".into(),
            roles: Vec::new(),
            path: "file.rs".into(),
            range: Range::new(0, 0, 0, 3),
        };
        let mut remaining = 1;
        section
            .retain(key, Err(Reason::LineMappingAmbiguous), &mut remaining)
            .unwrap();
        assert!(section.coverage == Coverage::Truncated);
        assert_eq!(section.counts.omitted, 1);
        assert_eq!(section.reasons.get(&Reason::ByteLimit), Some(&1));
        assert_eq!(section.counts.ambiguous, 0);
        assert_eq!(section.items.len(), 0);
        assert_eq!(remaining, 0);
    }

    #[test]
    fn projects_unchanged_lines_after_a_multi_line_replacement() {
        let diff = patch::parse(
            b"diff --git a/file b/file\n--- a/file\n+++ b/file\n@@ -4,3 +4,2 @@\n-one\n-two\n-three\n+new one\n+new two\n",
            "file",
        ).unwrap();
        assert!(matches!(
            project(&diff, Side::Old, 3),
            Some(Line::Mapped(3))
        ));
        assert!(matches!(
            project(&diff, Side::Old, 7),
            Some(Line::Mapped(6))
        ));
        assert!(matches!(
            project(&diff, Side::New, 6),
            Some(Line::Mapped(7))
        ));
        assert!(matches!(
            project(&diff, Side::New, 5),
            Some(Line::Edited(_))
        ));
    }

    #[test]
    fn maps_the_line_before_an_insertion_without_moving_it() {
        let diff = patch::parse(
            b"diff --git a/file b/file\n--- a/file\n+++ b/file\n@@ -1,0 +2 @@\n+extra\n",
            "file",
        )
        .unwrap();
        diff.qualify(&[], b"first\nlast\n", b"first\nextra\nlast\n")
            .unwrap();
        assert!(matches!(
            qualified_project(&diff, Side::Old, 1),
            Ok(Line::Mapped(1))
        ));
        assert!(matches!(
            qualified_project(&diff, Side::Old, 2),
            Ok(Line::Mapped(3))
        ));
    }
}
