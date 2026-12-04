use std::collections::BTreeMap;

use gosanja_schema::position::Range;
use gosanja_schema::snapshot::FileRow;
use sha2::{Digest, Sha256};

use super::{Checks, ReadSnapshot};
use crate::graph::LineIndex;
use crate::write::{Location, SourceReader};

/// Per file: number of lines, and the text when the source tree was given.
pub(super) type FileLines = BTreeMap<String, (u64, Option<Vec<u8>>)>;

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
    ) -> Option<Vec<u8>> {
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
        if digest != row.sha256.to_ascii_lowercase()
            || text.len() as u64 != row.bytes
            || LineIndex::new(&text).count() != row.lines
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
            let index = LineIndex::new(text);
            ok = index
                .range(range, gosanja_schema::position::PositionEncoding::Utf8)
                .is_some();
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
