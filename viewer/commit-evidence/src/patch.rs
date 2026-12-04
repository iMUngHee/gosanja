use std::{cell::OnceCell, collections::BTreeSet, ops::Range};

use crate::git::{Error, Git, SplitByte, lines};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sign {
    Added,
    Removed,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Edit {
    pub sign: Sign,
    pub line: u32,
    pub text: Vec<u8>,
    pub no_lf: bool,
}

#[derive(Debug)]
pub struct Hunk {
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
    pub edits: Vec<Edit>,
}

impl Hunk {
    fn span(&self, side: usize) -> Range<u32> {
        let (start, count) = if side == 0 {
            (self.old_start, self.old_count)
        } else {
            (self.new_start, self.new_count)
        };
        let start = start - u32::from(count != 0);
        start..start + count
    }

    fn coordinates(&self) -> (u32, u32, u32, u32) {
        let old = self.span(0);
        let new = self.span(1);
        (old.start, old.end, new.start, new.end)
    }
}

#[derive(Debug, Default)]
pub struct Patch {
    pub hunks: Vec<Hunk>,
    ambiguity: OnceCell<Ambiguity>,
    reverse_alignment: bool,
}

#[derive(Debug, Default)]
struct Ambiguity {
    lines: [Vec<Range<u32>>; 2],
    new_groups: Vec<Range<u32>>,
    new_gaps: Vec<u32>,
    new_insertion_groups: Vec<Range<u32>>,
}

impl Patch {
    pub fn is_qualified(&self) -> bool {
        self.ambiguity.get().is_some()
    }

    pub fn into_alignment(mut self, reverse: bool) -> Self {
        self.reverse_alignment = reverse;
        for hunk in &mut self.hunks {
            hunk.edits = Vec::new();
            if reverse {
                std::mem::swap(&mut hunk.old_start, &mut hunk.new_start);
                std::mem::swap(&mut hunk.old_count, &mut hunk.new_count);
            }
        }
        self
    }

    pub fn qualify(&self, alternates: &[Self], old: &[u8], new: &[u8]) -> Result<(), Error> {
        let old: Vec<_> = old.split_inclusive(|&byte| byte == b'\n').collect();
        let new: Vec<_> = new.split_inclusive(|&byte| byte == b'\n').collect();
        let mut ranges = [Vec::new(), Vec::new()];
        let mut remaining = (old.len() + new.len()).saturating_mul(8);
        for hunk in &self.hunks {
            let [old_span, new_span] = [hunk.span(0), hunk.span(1)];
            let start = [old_span.start, new_span.start];
            let end = [old_span.end, new_span.end];
            let left = old
                .get(..end[0] as usize)
                .ok_or(Error::Malformed)?
                .iter()
                .rev()
                .zip(
                    new.get(..end[1] as usize)
                        .ok_or(Error::Malformed)?
                        .iter()
                        .rev(),
                )
                .take(start[0].min(start[1]) as usize);
            let right = old
                .get(start[0] as usize..)
                .ok_or(Error::Malformed)?
                .iter()
                .zip(new.get(start[1] as usize..).ok_or(Error::Malformed)?)
                .take((old.len() - end[0] as usize).min(new.len() - end[1] as usize));

            // Shifting the hunk exposes an equal line on the opposite edge.
            // The source slices include line endings, including a final missing LF.
            let (left, right) = (slide(left, &mut remaining)?, slide(right, &mut remaining)?);
            for side in 0..2 {
                let possible = start[side] - left..end[side] + right;
                let certain = start[side] + right..end[side] - left;
                if certain.is_empty() {
                    ranges[side].push(possible);
                } else {
                    ranges[side].extend([possible.start..certain.start, certain.end..possible.end]);
                }
            }
        }

        for (side, (ranges, length)) in ranges.iter_mut().zip([old.len(), new.len()]).enumerate() {
            let length = u32::try_from(length).map_err(|_| Error::Limit)?;
            let primary = self.line_runs(side, length)?;
            for alternate in alternates {
                let secondary = alternate.line_runs(side, length)?;
                ranges.extend(disagreements(&primary, &secondary));
            }
            ranges.sort_unstable_by_key(|range| range.start);
            let mut merged: Vec<Range<u32>> = Vec::new();
            for range in ranges.drain(..) {
                append_range(&mut merged, range);
            }
            *ranges = merged;
        }
        // New ranges count removals in touched hunks and trace their parent lines.
        // Pure insertions contribute neither. Keep their boundary disagreements
        // for merge traces that have no clipped hunk to establish the bounds.
        let primary = self
            .hunks
            .iter()
            .map(Hunk::coordinates)
            .collect::<BTreeSet<_>>();
        let mut groups = BTreeSet::new();
        let mut gaps = BTreeSet::new();
        let mut insertions = BTreeSet::new();
        for alternate in alternates
            .iter()
            .filter(|alternate| !alternate.reverse_alignment)
        {
            let secondary = alternate.hunks.iter().map(Hunk::coordinates).collect();
            for &(old_start, old_end, start, end) in primary.symmetric_difference(&secondary) {
                if old_start == old_end {
                    insertions.insert((start, end));
                } else if start == end {
                    gaps.insert(start);
                } else {
                    groups.insert((start, end));
                }
            }
        }
        let [new_groups, new_insertion_groups] = [groups, insertions].map(|groups| {
            let mut ranges = Vec::new();
            for (start, end) in groups {
                append_range(&mut ranges, start..end);
            }
            ranges
        });
        self.ambiguity.get_or_init(|| Ambiguity {
            lines: ranges,
            new_groups,
            new_gaps: gaps.into_iter().collect(),
            new_insertion_groups,
        });
        Ok(())
    }

    pub fn ambiguity_bytes(&self) -> usize {
        self.ambiguity.get().map_or(0, |ambiguity| {
            ambiguity
                .lines
                .iter()
                .chain([&ambiguity.new_groups, &ambiguity.new_insertion_groups])
                .map(|side| side.capacity() * size_of::<Range<u32>>())
                .sum::<usize>()
                + ambiguity.new_gaps.capacity() * size_of::<u32>()
        })
    }

    fn line_runs(&self, side: usize, length: u32) -> Result<Vec<LineRun>, Error> {
        let mut runs = Vec::new();
        let mut cursor = 0;
        let mut offset = 0;
        for hunk in &self.hunks {
            let span = hunk.span(side);
            let opposite = hunk.span(1 - side);
            if span.start < cursor || span.end > length {
                return Err(Error::Malformed);
            }
            if cursor < span.start {
                runs.push(LineRun {
                    end: span.start,
                    offset: Some(offset),
                });
            }
            if !span.is_empty() {
                runs.push(LineRun {
                    end: span.end,
                    offset: None,
                });
            }
            cursor = span.end;
            offset = i64::from(opposite.end) - i64::from(span.end);
        }
        if cursor < length {
            runs.push(LineRun {
                end: length,
                offset: Some(offset),
            });
        }
        Ok(runs)
    }

    pub fn ambiguous(&self, sign: Sign, first: u32, last: u32) -> bool {
        let ambiguity = self.ambiguity.get().expect("qualified full patch");
        intersects(
            &ambiguity.lines[usize::from(sign == Sign::Added)],
            &(first - 1..last),
        )
    }

    pub fn ambiguous_definition_range(&self, sign: Sign, range: &Range<u32>) -> bool {
        if self.ambiguous(sign, range.start + 1, range.end) {
            return true;
        }
        if sign == Sign::Removed {
            return false;
        }
        let ambiguity = self.ambiguity.get().expect("qualified full patch");
        let next = ambiguity
            .new_gaps
            .partition_point(|gap| *gap <= range.start);
        intersects(&ambiguity.new_groups, range)
            || ambiguity
                .new_gaps
                .get(next)
                .is_some_and(|gap| *gap < range.end)
    }

    pub fn ambiguous_merge_range(&self, first: u32, last: u32) -> bool {
        let range = first - 1..last;
        let ambiguity = self.ambiguity.get().expect("qualified full patch");
        self.ambiguous_definition_range(Sign::Added, &range)
            || intersects(&ambiguity.new_insertion_groups, &range)
    }

    pub fn project_ranges(
        &self,
        sign: Sign,
        ranges: &[Range<u32>],
        remaining: &mut usize,
    ) -> Result<Vec<Range<u32>>, Error> {
        let side = usize::from(sign == Sign::Added);
        let mut projected = Vec::new();
        for range in ranges {
            *remaining = remaining.checked_sub(1).ok_or(Error::Limit)?;
            let first = self
                .hunks
                .partition_point(|hunk| hunk.span(side).end <= range.start);
            let mut offset = if first == 0 {
                0
            } else {
                let hunk = &self.hunks[first - 1];
                i64::from(hunk.span(1 - side).end) - i64::from(hunk.span(side).end)
            };
            let mut cursor = range.start;
            for hunk in &self.hunks[first..] {
                let span = hunk.span(side);
                if span.start >= range.end {
                    break;
                }
                *remaining = remaining.checked_sub(1).ok_or(Error::Limit)?;
                if cursor < span.start {
                    append_range(&mut projected, translate(cursor..span.start, offset)?);
                }
                let opposite = hunk.span(1 - side);
                if sign == Sign::Added {
                    // A backward range trace follows the whole parent block of a
                    // touched edit. A forward trace drops lines at their deletion.
                    append_range(&mut projected, opposite.clone());
                }
                cursor = span.end;
                offset = i64::from(opposite.end) - i64::from(span.end);
            }
            if cursor < range.end {
                append_range(&mut projected, translate(cursor..range.end, offset)?);
            }
        }
        Ok(projected)
    }
}

fn intersects(ranges: &[Range<u32>], target: &Range<u32>) -> bool {
    let next = ranges.partition_point(|range| range.end <= target.start);
    ranges
        .get(next)
        .is_some_and(|range| range.start < target.end)
}

fn translate(range: Range<u32>, offset: i64) -> Result<Range<u32>, Error> {
    let start = u32::try_from(i64::from(range.start) + offset).map_err(|_| Error::Malformed)?;
    let end = u32::try_from(i64::from(range.end) + offset).map_err(|_| Error::Malformed)?;
    Ok(start..end)
}

fn append_range(ranges: &mut Vec<Range<u32>>, range: Range<u32>) {
    if !range.is_empty() {
        if let Some(last) = ranges.last_mut().filter(|last| last.end >= range.start) {
            last.end = last.end.max(range.end);
        } else {
            ranges.push(range);
        }
    }
}

struct LineRun {
    end: u32,
    // Edits have no corresponding line. Mapped lines share a constant offset.
    offset: Option<i64>,
}

fn disagreements(primary: &[LineRun], alternate: &[LineRun]) -> Vec<Range<u32>> {
    let mut primary = primary.iter().peekable();
    let mut alternate = alternate.iter().peekable();
    let mut ranges = Vec::new();
    let mut start = 0;
    while let Some((left, right)) = primary.peek().zip(alternate.peek()) {
        let end = left.end.min(right.end);
        if left.offset != right.offset {
            ranges.push(start..end);
        }
        let advance_primary = left.end == end;
        let advance_alternate = right.end == end;
        if advance_primary {
            primary.next();
        }
        if advance_alternate {
            alternate.next();
        }
        start = end;
    }
    ranges
}

fn slide<'a>(
    lines: impl Iterator<Item = (&'a &'a [u8], &'a &'a [u8])>,
    remaining: &mut usize,
) -> Result<u32, Error> {
    let mut width = 0;
    for (old, new) in lines {
        *remaining = remaining.checked_sub(1).ok_or(Error::Limit)?;
        if old != new {
            break;
        }
        width += 1;
    }
    Ok(width)
}

pub fn parse(bytes: &[u8], path: &str) -> Result<Patch, Error> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(Patch::default());
    }
    let mut input = lines(bytes).peekable();
    if !input
        .next()
        .is_some_and(|row| row.starts_with(b"diff --git "))
    {
        return Err(Error::Malformed);
    }
    let mut headers = None;
    while let Some(line) = input.peek().copied() {
        if !line.starts_with(b"@@ ") {
            input.next();
            if let Some(old) = line.strip_prefix(b"--- ") {
                if headers.is_some() {
                    return Err(Error::Malformed);
                }
                let new = input
                    .next()
                    .and_then(|row| row.strip_prefix(b"+++ "))
                    .ok_or(Error::Malformed)?;
                let old = patch_path(old, b"a/")?;
                let new = patch_path(new, b"b/")?;
                if old.is_none() && new.is_none() {
                    return Err(Error::Malformed);
                }
                if old.as_deref().is_some_and(|p| p != path.as_bytes())
                    || new.as_deref().is_some_and(|p| p != path.as_bytes())
                {
                    return Err(Error::PathMismatch);
                }
                headers = Some(());
            } else if !(line.is_empty()
                || line.starts_with(b"index ")
                || line.starts_with(b"new file mode ")
                || line.starts_with(b"deleted file mode ")
                || line.starts_with(b"old mode ")
                || line.starts_with(b"new mode "))
            {
                return Err(Error::Malformed);
            }
            continue;
        }
        break;
    }
    let mut answer = Patch::default();
    while let Some(line) = input.next() {
        if line.is_empty() && input.peek().is_none() {
            break;
        }
        if headers.is_none() {
            return Err(Error::Malformed);
        }
        let parsed = hunk(line, &mut input)?;
        if answer.hunks.last().is_some_and(|previous| {
            previous.new_start > parsed.new_start
                || previous.new_start + previous.new_count > parsed.new_start + parsed.new_count
        }) {
            return Err(Error::Malformed);
        }
        answer.hunks.push(parsed);
    }
    Ok(answer)
}

fn hunk<'a>(
    line: &[u8],
    input: &mut std::iter::Peekable<impl Iterator<Item = &'a [u8]>>,
) -> Result<Hunk, Error> {
    let (mut old, mut new, old_count, new_count) = extents(line)?;
    let old_start = old;
    let new_start = new;
    let mut old_left = old_count;
    let mut new_left = new_count;
    let mut edits = Vec::new();
    while old_left > 0 || new_left > 0 {
        let row = input.next().ok_or(Error::Malformed)?;
        let (&indicator, text) = row.split_first().ok_or(Error::Malformed)?;
        let no_lf = input
            .peek()
            .is_some_and(|row| *row == b"\\ No newline at end of file");
        if no_lf {
            input.next();
        }
        if matches!(indicator, b'-' | b' ') && old_left > 0 {
            if indicator == b'-' {
                edits.push(Edit {
                    sign: Sign::Removed,
                    line: old,
                    text: text.to_vec(),
                    no_lf,
                });
            }
            old += 1;
            old_left -= 1;
        } else if indicator != b'+' {
            return Err(Error::Malformed);
        }
        if matches!(indicator, b'+' | b' ') && new_left > 0 {
            if indicator == b'+' {
                edits.push(Edit {
                    sign: Sign::Added,
                    line: new,
                    text: text.to_vec(),
                    no_lf,
                });
            }
            new += 1;
            new_left -= 1;
        } else if indicator != b'-' {
            return Err(Error::Malformed);
        }
    }
    if edits.is_empty() {
        return Err(Error::Malformed);
    }
    Ok(Hunk {
        old_start,
        old_count,
        new_start,
        new_count,
        edits,
    })
}

fn extents(line: &[u8]) -> Result<(u32, u32, u32, u32), Error> {
    let line = line.strip_prefix(b"@@ -").ok_or(Error::Malformed)?;
    let (old, suffix) = line.split_once_byte(b' ').ok_or(Error::Malformed)?;
    let suffix = suffix.strip_prefix(b"+").ok_or(Error::Malformed)?;
    let (new, tail) = suffix.split_once_byte(b' ').ok_or(Error::Malformed)?;
    if !tail.starts_with(b"@@") {
        return Err(Error::Malformed);
    }
    let (old, old_count) = extent(old)?;
    let (new, new_count) = extent(new)?;
    Ok((old, new, old_count, new_count))
}

fn extent(bytes: &[u8]) -> Result<(u32, u32), Error> {
    let (start, count) = bytes.split_once_byte(b',').unwrap_or((bytes, b"1"));
    let start = number(start)?;
    let count = number(count)?;
    if count > 0 && start == 0 || start.checked_add(count).is_none() {
        return Err(Error::Malformed);
    }
    Ok((start, count))
}

fn number(bytes: &[u8]) -> Result<u32, Error> {
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
        return Err(Error::Malformed);
    }
    std::str::from_utf8(bytes)
        .ok()
        .and_then(|s| s.parse().ok())
        .ok_or(Error::Malformed)
}

fn patch_path(bytes: &[u8], prefix: &[u8]) -> Result<Option<Vec<u8>>, Error> {
    let bytes = bytes.strip_suffix(b"\t").unwrap_or(bytes);
    if bytes == b"/dev/null" {
        return Ok(None);
    }
    let bytes = quoted_path(bytes)?;
    Ok(Some(
        bytes.strip_prefix(prefix).ok_or(Error::Malformed)?.to_vec(),
    ))
}

fn quoted_path(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let Some(quoted) = bytes.strip_prefix(b"\"") else {
        return Ok(bytes.to_vec());
    };
    let mut source = quoted
        .strip_suffix(b"\"")
        .ok_or(Error::Malformed)?
        .iter()
        .copied();
    let mut out = Vec::new();
    while let Some(byte) = source.next() {
        let value = match byte {
            b'\\' => match source.next().ok_or(Error::Malformed)? {
                b'\\' => b'\\',
                b'"' => b'"',
                b'a' => 7,
                b'b' => 8,
                b't' => b'\t',
                b'n' => b'\n',
                b'v' => 11,
                b'f' => 12,
                b'r' => b'\r',
                digit @ b'0'..=b'3' => {
                    let mut value = digit - b'0';
                    for _ in 0..2 {
                        let digit = source
                            .next()
                            .filter(|b| matches!(b, b'0'..=b'7'))
                            .ok_or(Error::Malformed)?;
                        value = value * 8 + (digit - b'0');
                    }
                    value
                }
                _ => return Err(Error::Malformed),
            },
            b'"' => return Err(Error::Malformed),
            literal => literal,
        };
        out.push(value);
    }
    Ok(out)
}

pub fn history(git: &Git, bytes: &[u8], path: &str) -> Result<Vec<(String, Patch)>, Error> {
    let mut parts = bytes.split(|&byte| byte == 0);
    if !parts
        .next()
        .is_some_and(|p| p.iter().all(u8::is_ascii_whitespace))
    {
        return Err(Error::Malformed);
    }
    let mut history = Vec::new();
    while let Some(oid) = parts.next() {
        let payload = parts.next().ok_or(Error::Malformed)?;
        let first = payload
            .iter()
            .position(|b| *b != b'\n')
            .unwrap_or(payload.len());
        history.push((git.oid(oid)?, parse(&payload[first..], path)?));
    }
    Ok(history)
}

#[derive(Debug)]
pub struct BlameLine {
    pub last_oid: String,
    pub last_line: u32,
    pub successor: Option<String>,
    pub text: Vec<u8>,
}

pub fn reverse(
    git: &Git,
    bytes: &[u8],
    path: &str,
    first: u32,
    last: u32,
) -> Result<Vec<BlameLine>, Error> {
    let mut input = lines(bytes);
    let mut result = Vec::new();
    for line in first..=last {
        let head = input.next().ok_or(Error::Malformed)?;
        let parts: Vec<_> = head.split(|&b| b == b' ').collect();
        if !(3..=4).contains(&parts.len()) || number(parts[2])? != line {
            return Err(Error::Malformed);
        }
        let last_oid = git.oid(parts[0])?;
        let last_line = number(parts[1])?;
        if last_line == 0 {
            return Err(Error::Malformed);
        }
        let mut successor = None;
        let mut file_seen = false;
        for meta in input.by_ref() {
            if let Some(text) = meta.strip_prefix(b"\t") {
                if !file_seen {
                    return Err(Error::Malformed);
                }
                result.push(BlameLine {
                    last_oid,
                    last_line,
                    successor,
                    text: text.to_vec(),
                });
                break;
            }
            if let Some(file) = meta.strip_prefix(b"filename ") {
                if file_seen {
                    return Err(Error::Malformed);
                }
                if quoted_path(file)? != path.as_bytes() {
                    return Err(Error::PathMismatch);
                }
                file_seen = true;
            } else if let Some(previous) = meta.strip_prefix(b"previous ") {
                let (oid, file) = previous.split_once_byte(b' ').ok_or(Error::Malformed)?;
                if successor.is_some() {
                    return Err(Error::Malformed);
                }
                if quoted_path(file)? != path.as_bytes() {
                    return Err(Error::PathMismatch);
                }
                successor = Some(git.oid(oid)?);
            }
        }
        if result.len() != (line - first + 1) as usize {
            return Err(Error::Malformed);
        }
    }
    if input.next().is_some() {
        return Err(Error::Malformed);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_inserted_line_is_certain_when_only_insertion_boundaries_differ() {
        let raw = b"diff --git a/file b/file\n--- a/file\n+++ b/file\n";
        let insertion = [raw.as_slice(), b"@@ -2,0 +3,2 @@\n+kept\n+edge\n"].concat();
        let primary = parse(&insertion, "file").unwrap();
        let alternate = parse(
            &[raw.as_slice(), b"@@ -1,0 +2,2 @@\n+edge\n+kept\n"].concat(),
            "file",
        )
        .unwrap();
        let before = b"before\nedge\nafter\n";
        let after = b"before\nedge\nkept\nedge\nafter\n";
        primary.qualify(&[alternate], before, after).unwrap();
        assert!(!primary.ambiguous_definition_range(Sign::Added, &(2..3)));
        assert!(primary.ambiguous_definition_range(Sign::Added, &(1..2)));
        assert!(primary.ambiguous_definition_range(Sign::Added, &(3..4)));

        let without_alternate = parse(&insertion, "file").unwrap();
        without_alternate.qualify(&[], before, after).unwrap();
        // The hunk can slide over the repeated edge without an alternate.
        // The extra storage for the disagreeing hunk bounds counts toward the cache limit.
        assert!(primary.ambiguity_bytes() > without_alternate.ambiguity_bytes());
    }

    #[test]
    fn only_the_intersection_of_slid_replacements_is_certain() {
        let diff = parse(
            b"diff --git a/file b/file\n--- a/file\n+++ b/file\n@@ -2,2 +2,3 @@\n-left\n-old\n+left\n+new\n+old\n",
            "file",
        )
        .unwrap();
        diff.qualify(
            &[],
            b"before\nleft\nold\nafter\nlast\n",
            b"before\nleft\nnew\nold\nafter\nlast\n",
        )
        .unwrap();
        assert!(diff.ambiguous(Sign::Removed, 2, 3));
        assert!(diff.ambiguous(Sign::Added, 2, 2));
        assert!(!diff.ambiguous(Sign::Added, 3, 3));
        assert!(diff.ambiguous(Sign::Added, 4, 4));
        assert!(diff.ambiguous(Sign::Added, 5, 5));
        assert!(!diff.ambiguous(Sign::Added, 6, 6));
    }

    #[test]
    fn retains_quoted_paths_and_no_final_lf() {
        let raw = b"diff --git x y\n--- \"a/caf\\303\\251\\tname\"\n+++ \"b/caf\\303\\251\\tname\"\n@@ -1 +1 @@\n-before\r\n\\ No newline at end of file\n+after\r\n";
        let result = parse(raw, "café\tname").unwrap();
        assert_eq!(
            result.hunks[0].edits,
            [
                Edit {
                    sign: Sign::Removed,
                    line: 1,
                    text: b"before\r".to_vec(),
                    no_lf: true
                },
                Edit {
                    sign: Sign::Added,
                    line: 1,
                    text: b"after\r".to_vec(),
                    no_lf: false
                },
            ]
        );
        assert!(parse(raw, "café name").is_err());
    }

    #[test]
    fn git_path_escape_grammar_is_exact() {
        assert_eq!(
            quoted_path(br#""\\\"\a\b\t\n\v\f\r\377""#).unwrap(),
            [b'\\', b'"', 7, 8, b'\t', b'\n', 11, 12, b'\r', 255]
        );
        for invalid in [
            br#""\400""#.as_slice(),
            br#""\38x""#,
            br#""\q""#,
            br#""partial"#,
        ] {
            assert!(quoted_path(invalid).is_err());
        }
    }

    #[test]
    fn rejects_truncated_or_misaligned_hunks() {
        let raw = b"diff --git a/file b/file\n--- a/file\n+++ b/file\n";
        for tail in [
            b"@@ -1,2 +1 @@\n-before\n+after\n".as_slice(),
            b"@@ -0,1 +1 @@\n-before\n+after\n",
            b"@@ -1 +1 @@\n-before\n+after\n+unaccounted\n",
            b"@@ -1,0 +1 @@\n-before\n+after\n",
            b"@@ -4294967295 +1 @@\n-before\n+after\n",
        ] {
            assert!(parse(&[raw, tail].concat(), "file").is_err());
        }
    }
}
