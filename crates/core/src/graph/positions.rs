use std::collections::HashMap;

use gosanja_schema::position::{PositionEncoding, Range};

/// About the bytes a conversion reads of a line at most. A generated file can hold tens of
/// thousands of positions on one line, and each is converted on its own.
const STRIDE: usize = 1024;

/// The lines of a source file, split at `\n`, for converting columns to UTF-8 bytes.
#[derive(Debug)]
pub struct LineIndex<'a> {
    text: &'a [u8],
    lines: Vec<&'a [u8]>,
    /// The checkpoints of each line longer than [`STRIDE`]; `None` when it is not UTF-8.
    long: HashMap<usize, Option<Vec<Checkpoint>>>,
}

/// The start of a character on its line, as a column of each unit.
#[derive(Debug, Clone, Copy, Default)]
struct Checkpoint {
    utf8: usize,
    utf16: usize,
    utf32: usize,
}

impl Checkpoint {
    fn column(self, unit: PositionEncoding) -> usize {
        match unit {
            PositionEncoding::Utf8 => self.utf8,
            PositionEncoding::Utf16 => self.utf16,
            PositionEncoding::Utf32 => self.utf32,
        }
    }

    fn after(self, c: char) -> Self {
        Self {
            utf8: self.utf8 + c.len_utf8(),
            utf16: self.utf16 + c.len_utf16(),
            utf32: self.utf32 + 1,
        }
    }
}

/// The line's start and then the first character at least [`STRIDE`] bytes after the last one.
fn checkpoints(line: &[u8]) -> Option<Vec<Checkpoint>> {
    let mut at = Checkpoint::default();
    let mut points = vec![at];
    for c in std::str::from_utf8(line).ok()?.chars() {
        if at.utf8 - points[points.len() - 1].utf8 >= STRIDE {
            points.push(at);
        }
        at = at.after(c);
    }
    Some(points)
}

impl<'a> LineIndex<'a> {
    /// Indexes the lines of `text`.
    #[must_use]
    pub fn new(text: &'a [u8]) -> Self {
        let lines: Vec<_> = text.split(|&b| b == b'\n').collect();
        let long = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| line.len() > STRIDE)
            .map(|(number, line)| (number, checkpoints(line)))
            .collect();
        Self { text, lines, long }
    }

    /// Lines as `files.jsonl` counts them: a final line without `\n` counts, an empty tail
    /// does not.
    #[must_use]
    pub fn count(&self) -> u64 {
        // `lines` has one more piece than the text has newlines.
        let newlines = self.lines.len() as u64 - 1;
        newlines + u64::from(!self.text.is_empty() && !self.text.ends_with(b"\n"))
    }

    /// The UTF-8 byte column of `col`, counted in `unit`, on `line`; `None` when the position
    /// is past the end of the line or inside a character.
    #[must_use]
    pub fn byte_column(&self, line: u32, col: u32, unit: PositionEncoding) -> Option<u32> {
        let line = line as usize;
        let text = *self.lines.get(line)?;
        let col = col as usize;
        if unit == PositionEncoding::Utf8 {
            let on_boundary = text.get(col).is_none_or(|&b| (b & 0xC0) != 0x80);
            return if col <= text.len() && on_boundary {
                u32::try_from(col).ok()
            } else {
                None
            };
        }
        let (mut at, end) = match self.long.get(&line) {
            None => (Checkpoint::default(), text.len()),
            Some(points) => {
                let points = points.as_ref()?;
                // The first checkpoint is the line's start, which no column lies before.
                let next = points.partition_point(|point| point.column(unit) <= col);
                let end = points.get(next).map_or(text.len(), |point| point.utf8);
                (points[next - 1], end)
            }
        };
        let mut chars = std::str::from_utf8(&text[at.utf8..end]).ok()?.chars();
        while at.column(unit) < col {
            at = at.after(chars.next()?);
        }
        (at.column(unit) == col)
            .then(|| u32::try_from(at.utf8).ok())
            .flatten()
    }

    /// Converts a range counted in `unit` to UTF-8 bytes; `None` when either end is not a
    /// position in the text or the range ends before it starts.
    #[must_use]
    pub fn range(&self, range: Range, unit: PositionEncoding) -> Option<Range> {
        let [sl, sc, el, ec] = range.0;
        let range = Range::new(
            sl,
            self.byte_column(sl, sc, unit)?,
            el,
            self.byte_column(el, ec, unit)?,
        );
        (range.start() <= range.end()).then_some(range)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_convert_from_each_unit_to_utf8_bytes() {
        let text = "    [\"🦀\", &empty()]\n".as_bytes();
        let lines = LineIndex::new(text);
        assert_eq!(lines.byte_column(0, 14, PositionEncoding::Utf8), Some(14));
        assert_eq!(lines.byte_column(0, 12, PositionEncoding::Utf16), Some(14));
        assert_eq!(lines.byte_column(0, 11, PositionEncoding::Utf32), Some(14));
        assert_eq!(lines.byte_column(0, 7, PositionEncoding::Utf8), None);
        assert_eq!(lines.byte_column(0, 7, PositionEncoding::Utf16), None);
        assert_eq!(lines.byte_column(0, 99, PositionEncoding::Utf32), None);
        assert_eq!(lines.byte_column(0, 99, PositionEncoding::Utf8), None);
        assert_eq!(lines.byte_column(1, 0, PositionEncoding::Utf8), Some(0));
        assert_eq!(lines.byte_column(2, 0, PositionEncoding::Utf8), None);
        assert_eq!(lines.count(), 1);
        assert_eq!(LineIndex::new(b"a\nb").count(), 2);
        assert_eq!(LineIndex::new(b"").count(), 0);
    }

    #[test]
    fn a_long_line_converts_as_its_characters_count() {
        let line = "ab🦀é,".repeat(STRIDE);
        let text = format!("first\n{line}\nlast");
        let lines = LineIndex::new(text.as_bytes());
        for unit in [PositionEncoding::Utf16, PositionEncoding::Utf32] {
            let mut starts = HashMap::new();
            let mut col = 0;
            for (byte, c) in line.char_indices() {
                starts.insert(col, u32::try_from(byte).unwrap());
                col += if unit == PositionEncoding::Utf16 {
                    u32::try_from(c.len_utf16()).unwrap()
                } else {
                    1
                };
            }
            starts.insert(col, u32::try_from(line.len()).unwrap());
            for col in 0..col + 3 {
                assert_eq!(
                    lines.byte_column(1, col, unit),
                    starts.get(&col).copied(),
                    "{unit:?} {col}"
                );
            }
            assert_eq!(lines.byte_column(2, 4, unit), Some(4));
        }
    }

    #[test]
    fn a_long_line_that_is_not_utf8_has_no_columns_of_another_unit() {
        let mut text = vec![b'a'; 4 * STRIDE];
        text.push(0xFF);
        let lines = LineIndex::new(&text);
        assert_eq!(lines.byte_column(0, 1, PositionEncoding::Utf16), None);
        assert_eq!(lines.byte_column(0, 1, PositionEncoding::Utf8), Some(1));
    }

    #[test]
    fn line_end_is_a_position_in_every_unit() {
        let lines = LineIndex::new("aé\n".as_bytes());
        assert_eq!(lines.byte_column(0, 3, PositionEncoding::Utf8), Some(3));
        assert_eq!(lines.byte_column(0, 2, PositionEncoding::Utf16), Some(3));
        assert_eq!(lines.byte_column(0, 2, PositionEncoding::Utf32), Some(3));
        assert_eq!(lines.byte_column(0, 3, PositionEncoding::Utf16), None);
        assert_eq!(
            lines.range(Range::new(0, 2, 0, 1), PositionEncoding::Utf8),
            None
        );
    }
}
