use gosanja_schema::position::{PositionEncoding, Range};

/// The lines of a source file, split at `\n`, for converting columns to UTF-8 bytes.
#[derive(Debug)]
pub struct LineIndex<'a> {
    text: &'a [u8],
    lines: Vec<&'a [u8]>,
}

impl<'a> LineIndex<'a> {
    /// Indexes the lines of `text`.
    #[must_use]
    pub fn new(text: &'a [u8]) -> Self {
        Self {
            text,
            lines: text.split(|&b| b == b'\n').collect(),
        }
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
        let text = *self.lines.get(line as usize)?;
        let col = col as usize;
        if unit == PositionEncoding::Utf8 {
            let on_boundary = text.get(col).is_none_or(|&b| (b & 0xC0) != 0x80);
            return if col <= text.len() && on_boundary {
                u32::try_from(col).ok()
            } else {
                None
            };
        }
        let text = std::str::from_utf8(text).ok()?;
        let mut units = 0;
        for (byte, c) in text.char_indices() {
            if units == col {
                return u32::try_from(byte).ok();
            }
            units += if unit == PositionEncoding::Utf16 {
                c.len_utf16()
            } else {
                1
            };
            if units > col {
                return None;
            }
        }
        if units == col {
            u32::try_from(text.len()).ok()
        } else {
            None
        }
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
