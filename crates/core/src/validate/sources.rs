use std::collections::BTreeMap;

use gosanja_schema::position::Range;
use gosanja_schema::snapshot::FileRow;
use sha2::{Digest, Sha256};

use super::{Checks, ReadSnapshot};
use crate::source::{Location, SourceReader};

/// Per file: number of lines, and the text when the source tree was given.
pub(super) type FileLines = BTreeMap<String, (u64, Option<SourceText>)>;

/// The bytes between two places of a source whose line is recorded.
const STRIDE: usize = 256;

/// A source, with the number of line breaks before every [`STRIDE`]th byte. A lookup then reads
/// one stride, and the record stays small beside a text of many short lines.
pub(super) struct SourceText {
    bytes: Vec<u8>,
    breaks: Vec<usize>,
    lines: u64,
}

impl SourceText {
    fn new(bytes: Vec<u8>) -> Self {
        let mut breaks = Vec::with_capacity(bytes.len().div_ceil(STRIDE));
        let mut seen = 0;
        for stride in bytes.chunks(STRIDE) {
            breaks.push(seen);
            for &byte in stride {
                seen += usize::from(byte == b'\n');
            }
        }
        let tail = !bytes.is_empty() && !bytes.ends_with(b"\n");
        Self {
            bytes,
            breaks,
            lines: seen as u64 + u64::from(tail),
        }
    }

    /// The offset at which `line` starts.
    fn start(&self, line: usize) -> Option<usize> {
        if line == 0 {
            return Some(0);
        }
        // The break that starts the line is in the last stride with fewer breaks before it.
        let stride = self
            .breaks
            .partition_point(|&before| before < line)
            .checked_sub(1)?;
        let from = stride * STRIDE;
        let nth = line - self.breaks[stride] - 1;
        self.bytes[from..]
            .iter()
            .take(STRIDE)
            .enumerate()
            .filter(|(_, byte)| **byte == b'\n')
            .nth(nth)
            .map(|(at, _)| from + at + 1)
    }

    /// Whether a UTF-8 column lies on its line, its end included, and between two characters.
    fn has(&self, (line, col): (u32, u32)) -> bool {
        let line = line as usize;
        let Some(start) = self.start(line) else {
            return false;
        };
        let end = line
            .checked_add(1)
            .and_then(|next| self.start(next))
            .map_or(self.bytes.len(), |next| next - 1);
        let between = |at| self.bytes.get(at).is_none_or(|byte| byte & 0xC0 != 0x80);
        start
            .checked_add(col as usize)
            .is_some_and(|at| at <= end && between(at))
    }
}

impl Checks {
    pub(super) fn files(
        &mut self,
        snap: &ReadSnapshot,
        sources: Option<&dyn SourceReader>,
    ) -> FileLines {
        let mut out = FileLines::new();
        for (line, row) in &snap.files {
            let text = sources.and_then(|s| self.source(*line, row, s));
            out.insert(row.path.clone(), (row.lines, text));
        }
        out
    }

    fn source(
        &mut self,
        line: usize,
        row: &FileRow,
        sources: &dyn SourceReader,
    ) -> Option<SourceText> {
        let text = match sources.locate(&row.path) {
            Location::Outside => {
                self.diag(
                    "files.jsonl",
                    line,
                    "source-mismatch",
                    format!("{} leads outside the root", row.path),
                );
                return None;
            }
            Location::Inside => match sources.read(&row.path) {
                Ok(text) => text,
                Err(e) => {
                    self.diag(
                        "files.jsonl",
                        line,
                        "source-mismatch",
                        format!("{}: {e}", row.path),
                    );
                    return None;
                }
            },
        };
        let digest = crate::graph::hex(&Sha256::digest(&text));
        let text = SourceText::new(text);
        if digest != row.sha256.to_ascii_lowercase()
            || text.bytes.len() as u64 != row.bytes
            || text.lines != row.lines
        {
            self.diag(
                "files.jsonl",
                line,
                "source-mismatch",
                format!("{} differs from the source tree", row.path),
            );
        }
        Some(text)
    }

    /// Whether `range` lies in `file`: within its line count, and with the source, on
    /// character boundaries within each line.
    pub(super) fn position(
        &mut self,
        name: &'static str,
        line: usize,
        lines: &FileLines,
        file: &str,
        range: Range,
    ) {
        let Some((count, text)) = lines.get(file) else {
            self.diag(
                name,
                line,
                "unknown-file",
                format!("{file} is not in files.jsonl"),
            );
            return;
        };
        let ends_ok =
            |(l, c): (u32, u32)| u64::from(l) < *count || (u64::from(l) == *count && c == 0);
        let mut ok = ends_ok(range.start()) && ends_ok(range.end()) && range.start() <= range.end();
        if let (true, Some(text)) = (ok, text) {
            ok = text.has(range.start()) && text.has(range.end());
        }
        if !ok {
            self.diag(
                name,
                line,
                "position-outside-file",
                format!("{:?} is not a range of {file}", range.0),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use gosanja_schema::position::PositionEncoding;

    use super::*;
    use crate::graph::LineIndex;

    #[test]
    fn a_source_has_the_positions_its_lines_have() {
        let long = "ab🦀é,".repeat(STRIDE);
        for text in [
            String::new(),
            "\n".into(),
            "a".into(),
            "é\n\nb".into(),
            "\n".repeat(3 * STRIDE),
            format!("{}\n", "x".repeat(STRIDE - 1)).repeat(3),
            format!("{long}\nshort\n{long}"),
        ] {
            let source = SourceText::new(text.clone().into_bytes());
            let lines = LineIndex::new(text.as_bytes());
            assert_eq!(source.lines, lines.count());
            let count = u32::try_from(source.lines).unwrap();
            for line in (0..count + 2).chain([u32::MAX]) {
                let stride = u32::try_from(STRIDE).unwrap();
                let near = [0, 1, 2, 3, 6, 7, stride - 2, stride - 1, stride, stride + 1];
                let end = 9 * stride;
                for col in near.into_iter().chain(end - 3..end + 3).chain([u32::MAX]) {
                    assert_eq!(
                        source.has((line, col)),
                        lines
                            .byte_column(line, col, PositionEncoding::Utf8)
                            .is_some(),
                        "{line}:{col} of {} bytes",
                        text.len()
                    );
                }
            }
        }
    }
}
