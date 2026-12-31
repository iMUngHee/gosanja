use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use gosanja_schema::position::{Range, Site};
use gosanja_schema::snapshot::Rel;
use gosanja_viewer_model::SnapshotModel;
use serde::{Deserialize, Serialize, Serializer};

use crate::Result;
use crate::evidence::{
    Context, Coverage, LineCommit, Method, Reason, Section, Side, Status, TraceResult, entry_parts,
    source_reason,
};
use crate::git;
use crate::patch::{Edit, Patch, Sign};

const COMMANDS: usize = 8_000;
const ENTRIES: usize = 25_000;
pub(super) const BYTES: usize = 16 * 1024 * 1024;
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
    #[serde(skip)]
    first_ordinal: usize,
}

impl ReferenceRow {
    fn identity(&self) -> (&str, &str, &[String]) {
        (
            &self.from,
            &self.to,
            self.roles.as_deref().unwrap_or_default(),
        )
    }

    fn sites(&self) -> &[Site] {
        self.sites.as_deref().unwrap_or_default()
    }
}

pub(super) type ReferenceRows = Vec<ReferenceRow>;

pub(super) fn read_rows(bytes: &[u8]) -> Result<ReferenceRows> {
    let mut rows = Vec::new();
    let mut next_ordinal = 0;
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
            row.first_ordinal = next_ordinal;
            next_ordinal += row.sites().len();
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
struct OmittedSites {
    recorded: usize,
    #[serde(serialize_with = "hex_bits")]
    omitted_bits: Vec<u8>,
}

fn hex_bits<S: Serializer>(bits: &[u8], serializer: S) -> std::result::Result<S::Ok, S::Error> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bits.len() * 2);
    for &byte in bits {
        output.push(char::from(HEX[(byte >> 4) as usize]));
        output.push(char::from(HEX[(byte & 0xf) as usize]));
    }
    serializer.serialize_str(&output)
}

#[derive(Serialize)]
struct OmissionIndex {
    old: OmittedSites,
    new: OmittedSites,
}

impl OmissionIndex {
    fn reserve(recorded: [usize; 2], remaining: &mut usize) -> Result<Self> {
        let [old, new] = recorded.map(|recorded| OmittedSites {
            recorded,
            omitted_bits: Vec::new(),
        });
        let mut index = Self { old, new };
        let [old_bytes, new_bytes] = recorded.map(|count| count.div_ceil(8));
        let bytes = r#","omission_index":"#.len()
            + serde_json::to_vec(&index)?.len()
            + 2 * (old_bytes + new_bytes);
        *remaining = remaining.checked_sub(bytes).ok_or(
            "reference-site omission index exceeds the attachment byte allowance; use --reference-sites for 1.1",
        )?;
        index.old.omitted_bits.resize(old_bytes, 0);
        index.new.omitted_bits.resize(new_bytes, 0);
        Ok(index)
    }
}

#[derive(Serialize)]
pub(super) struct ReferenceSection {
    coverage: Coverage,
    counts: Counts,
    reasons: BTreeMap<Reason, usize>,
    git_calls: usize,
    items: Vec<Entry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    omission_index: Option<OmissionIndex>,
}

impl ReferenceSection {
    fn new() -> Self {
        Self {
            coverage: Coverage::Complete,
            counts: Counts::default(),
            reasons: BTreeMap::new(),
            git_calls: 0,
            items: Vec::new(),
            omission_index: None,
        }
    }

    fn omit(&mut self, reason: Reason, side: Side, ordinals: impl ExactSizeIterator<Item = usize>) {
        let count = ordinals.len();
        self.counts.omitted += count;
        *self.reasons.entry(reason).or_default() += count;
        if self.coverage == Coverage::Complete {
            self.coverage = Coverage::Truncated;
        }
        if let Some(index) = &mut self.omission_index {
            let bits = match side {
                Side::Old => &mut index.old.omitted_bits,
                Side::New => &mut index.new.omitted_bits,
            };
            for ordinal in ordinals {
                bits[ordinal / 8] |= 1 << (ordinal % 8);
            }
        }
    }

    fn omit_group(&mut self, reason: Reason, side: Side, sites: &Group<'_>) {
        self.omit(
            reason,
            side,
            sites.iter().map(|&(row, index)| row.first_ordinal + index),
        );
    }

    fn retain(
        &mut self,
        key: Key,
        ordinal: usize,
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
            self.omit(Reason::ByteLimit, item.key.side, std::iter::once(ordinal));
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

type Group<'a> = Vec<(&'a ReferenceRow, usize)>;
type Proofs = BTreeMap<u32, TraceResult<Rc<Vec<LineCommit>>>>;

pub(super) fn build(
    context: &mut Context<'_>,
    history: &Section,
    rows: &[ReferenceRows; 2],
    models: [&SnapshotModel; 2],
    available_bytes: usize,
    include_omission_index: bool,
) -> Result<ReferenceSection> {
    let mut section = ReferenceSection::new();
    let mut remaining = available_bytes.saturating_sub(1024);
    if include_omission_index {
        let recorded = rows
            .each_ref()
            .map(|side| side.iter().map(|row| row.sites().len()).sum::<usize>());
        section.omission_index = Some(OmissionIndex::reserve(recorded, &mut remaining)?);
    }
    let mut groups: BTreeMap<(bool, Side, &str), Group<'_>> = BTreeMap::new();
    for (side, rows) in [Side::Old, Side::New].into_iter().zip(rows) {
        for row in rows {
            for (index, site) in row.sites().iter().enumerate() {
                section.counts.recorded += 1;
                let [line, start, end_line, end] = site.range().0;
                if line == end_line && start < end {
                    groups
                        .entry((index != 0, side, site.file()))
                        .or_default()
                        .push((row, index));
                } else {
                    section.omit(
                        Reason::UnsupportedRange,
                        side,
                        std::iter::once(row.first_ordinal + index),
                    );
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
        // Name the cause even when there are no supported sites to omit.
        section.reasons.entry(reason).or_default();
        for ((_, side, _), sites) in &groups {
            section.omit_group(reason, *side, sites);
        }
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
        remaining,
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
            self.section.omit_group(reason, side, sites);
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
        for &(row, index) in sites {
            let ordinal = row.first_ordinal + index;
            if let Some(reason) = self.limit() {
                self.section.omit(reason, side, std::iter::once(ordinal));
                continue;
            }
            let range = row.sites()[index].range();
            let result = match &prepared {
                Ok(file) => {
                    let line = range.0[0].checked_add(1);
                    let Some(line) = line else {
                        self.section
                            .omit(Reason::RangeInvalid, side, std::iter::once(ordinal));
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
                self.section
                    .omit(Reason::TraceLimit, side, std::iter::once(ordinal));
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
            self.section
                .retain(key, ordinal, result, &mut self.remaining)?;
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
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" | "svelte" | "astro" => {
            Some(Language::JavaScript)
        }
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
    fn a_component_holds_the_language_of_its_scripts() {
        for component in ["src/Card.svelte", "src/Card.astro"] {
            assert!(comparable_languages("src/card.ts", component));
            assert!(!comparable_languages("src/card.rs", component));
        }
    }

    #[test]
    fn exhausted_byte_allowance_counts_the_omitted_site() {
        let mut section = ReferenceSection::new();
        section.omission_index = Some(OmissionIndex::reserve([9, 0], &mut 1024).unwrap());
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
            .retain(key, 8, Err(Reason::LineMappingAmbiguous), &mut remaining)
            .unwrap();
        assert!(section.coverage == Coverage::Truncated);
        assert_eq!(section.counts.omitted, 1);
        assert_eq!(section.reasons.get(&Reason::ByteLimit), Some(&1));
        assert_eq!(section.counts.ambiguous, 0);
        assert_eq!(section.items.len(), 0);
        assert_eq!(remaining, 0);
        let output = serde_json::to_value(section).unwrap();
        assert_eq!(output["omission_index"]["old"]["omitted_bits"], "0001");
        assert_eq!(output["omission_index"]["new"]["omitted_bits"], "");
    }

    #[test]
    fn index_reserves_its_exact_json_size_before_retaining_items() {
        let expected = r#","omission_index":{"old":{"recorded":17,"omitted_bits":"000000"},"new":{"recorded":1,"omitted_bits":"00"}}"#;
        let mut remaining = expected.len() - 1;
        let error = OmissionIndex::reserve([17, 1], &mut remaining)
            .err()
            .expect("an incomplete index must fail");
        assert!(error.to_string().contains("omission index exceeds"));
        assert_eq!(remaining, expected.len() - 1);

        let mut remaining = expected.len();
        let index = OmissionIndex::reserve([17, 1], &mut remaining).unwrap();
        assert_eq!(remaining, 0);
        assert_eq!(
            format!(
                ",\"omission_index\":{}",
                serde_json::to_string(&index).unwrap()
            ),
            expected
        );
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
