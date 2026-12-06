use std::borrow::Cow;
use std::fmt::{self, Write as _};

use gosanja_schema::position::Range;
use gosanja_schema::snapshot::{
    EntityRow, Evidence, GapKind, GapRow, Layer, OutlineKind, OutlineNode, Rel,
};
use sha2::{Digest, Sha256};

use crate::coverage::{Coverage, CoverageSlice};
use crate::index::{SnapshotModel, ordered};
use crate::query::RelationId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceError {
    MissingFile,
    MissingDigest,
    SizeMismatch,
    DigestMismatch,
    InvalidUtf8,
    Limit,
}

impl fmt::Display for SourceError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str(match self {
            Self::MissingFile => "source file is not recorded",
            Self::MissingDigest => "snapshot has no digest for this path",
            Self::SizeMismatch => "source length differs from the snapshot",
            Self::DigestMismatch => "source SHA-256 differs from the snapshot",
            Self::InvalidUtf8 => "verified source is not UTF-8",
            Self::Limit => "source exceeds byte limit",
        })
    }
}

impl std::error::Error for SourceError {}

/// A zero-based column in one of the supported coordinate units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    Utf8(u32),
    Utf16(u32),
    Scalar(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub line: u32,
    pub utf8: u32,
    pub utf16: u32,
    pub scalar: u32,
    pub offset: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionError {
    Line,
    Column,
    Offset,
    Reversed,
    Limit,
}

impl fmt::Display for PositionError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str(match self {
            Self::Line => "line is outside the source",
            Self::Column => "column is outside the line or inside a character",
            Self::Offset => "byte offset is outside the source",
            Self::Reversed => "range ends before it starts",
            Self::Limit => "source coordinate exceeds the position representation",
        })
    }
}

impl std::error::Error for PositionError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceRange {
    pub start: Position,
    pub end: Position,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceLayer<'a> {
    DefinitionName {
        entity: &'a EntityRow,
    },
    DefinitionBody {
        entity: &'a EntityRow,
    },
    Declaration {
        entity: &'a EntityRow,
    },
    Relation {
        id: RelationId,
        kind: Rel,
        target: &'a str,
    },
    Outline {
        entity: &'a EntityRow,
        node: &'a OutlineNode,
    },
    Opaque {
        entity: &'a EntityRow,
        node: &'a OutlineNode,
    },
    Gap(&'a GapRow),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceSpan<'a> {
    pub layer: SourceLayer<'a>,
    pub recorded: Range,
    /// A rejected span retains its fact and raw range but cannot be used as an anchor.
    pub anchor: Result<SourceRange, PositionError>,
    pub provenance: &'a str,
}

/// The precision that the snapshot establishes for a call without an end position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallAnchor {
    Line(u32),
    Point(Position),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallObservation<'a> {
    pub relation: RelationId,
    pub target: &'a str,
    pub evidence: &'a Evidence,
    pub provenance: &'a str,
    pub anchor: Result<CallAnchor, PositionError>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceCandidate<'a> {
    pub file: &'a str,
    pub name: Range,
    pub body: Option<Range>,
    pub provenance: &'a str,
    pub body_provenance: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointMatch<'a> {
    pub entity: &'a EntityRow,
    pub breadcrumb: Vec<&'a EntityRow>,
    pub range: SourceRange,
}

/// A borrowed, digest-verified source and its original line boundaries.
#[derive(Debug)]
pub struct SourceView<'a> {
    model: &'a SnapshotModel,
    file: usize,
    text: &'a str,
    line_starts: Cow<'a, [usize]>,
}

/// Verified source bytes and their line boundaries, reusable across model queries.
#[derive(Debug)]
pub struct VerifiedSource {
    path: String,
    digest: String,
    text: String,
    line_starts: Vec<usize>,
}

impl SnapshotModel {
    /// Attaches exact source bytes for a path before exposing text or anchors.
    ///
    /// # Errors
    ///
    /// Rejects unavailable, oversized, altered or non-UTF-8 source.
    pub fn source<'a>(
        &'a self,
        path: &str,
        bytes: &'a [u8],
    ) -> Result<SourceView<'a>, SourceError> {
        let file = self.verify_source_bytes(path, bytes)?;
        let text = std::str::from_utf8(bytes).map_err(|_| SourceError::InvalidUtf8)?;
        Ok(SourceView {
            model: self,
            file,
            text,
            line_starts: Cow::Owned(line_starts(bytes)),
        })
    }

    /// Verifies and indexes owned source once for repeated use.
    ///
    /// # Errors
    ///
    /// Rejects unavailable, oversized, altered or non-UTF-8 source.
    pub fn verify_source(
        &self,
        path: String,
        bytes: Vec<u8>,
    ) -> Result<VerifiedSource, SourceError> {
        let file = self.verify_source_bytes(&path, &bytes)?;
        let text = String::from_utf8(bytes).map_err(|_| SourceError::InvalidUtf8)?;
        Ok(VerifiedSource {
            path,
            digest: self.tables.files[file].sha256.clone(),
            line_starts: line_starts(text.as_bytes()),
            text,
        })
    }

    /// Borrows preverified bytes and their line index for a matching snapshot file.
    ///
    /// # Errors
    ///
    /// Rejects a path, length or digest that differs from this snapshot, and source
    /// above this model's source limit.
    pub fn verified_source<'a>(
        &'a self,
        source: &'a VerifiedSource,
    ) -> Result<SourceView<'a>, SourceError> {
        let file = self.source_file(&source.path, source.text.len())?;
        if !source
            .digest
            .eq_ignore_ascii_case(&self.tables.files[file].sha256)
        {
            return Err(SourceError::DigestMismatch);
        }
        Ok(SourceView {
            model: self,
            file,
            text: &source.text,
            line_starts: Cow::Borrowed(&source.line_starts),
        })
    }

    fn source_file(&self, path: &str, length: usize) -> Result<usize, SourceError> {
        let file = self.file_index(path).ok_or_else(|| {
            if self
                .tables
                .gaps
                .iter()
                .any(|gap| gap.file.as_deref() == Some(path))
            {
                SourceError::MissingDigest
            } else {
                SourceError::MissingFile
            }
        })?;
        if length > self.source_limit {
            return Err(SourceError::Limit);
        }
        if length as u64 != self.tables.files[file].bytes {
            return Err(SourceError::SizeMismatch);
        }
        Ok(file)
    }

    fn verify_source_bytes(&self, path: &str, bytes: &[u8]) -> Result<usize, SourceError> {
        let file = self.source_file(path, bytes.len())?;
        let mut digest = String::with_capacity(64);
        for byte in Sha256::digest(bytes) {
            write!(digest, "{byte:02x}").expect("writing to a string cannot fail");
        }
        if !digest.eq_ignore_ascii_case(&self.tables.files[file].sha256) {
            return Err(SourceError::DigestMismatch);
        }
        Ok(file)
    }

    /// Returns definition or declaration candidates in snapshot coordinates. Attach source to use them as anchors.
    #[must_use]
    pub fn source_candidates(&self, key: &str) -> Option<Vec<SourceCandidate<'_>>> {
        let id = self.entity_index(key)?;
        let row = &self.tables.entities[id];
        let mut sites = Vec::new();
        let ids = &self.entities[id].members;
        for entity in std::iter::once(row).chain(ids.iter().map(|&id| &self.tables.entities[id])) {
            sites.extend(entity.def.iter().map(|def| SourceCandidate {
                file: &def.file,
                name: def.name,
                body: def.body,
                provenance: &entity.src,
                body_provenance: def.body_src.as_deref(),
            }));
            sites.extend(entity.decls.iter().flatten().map(|decl| SourceCandidate {
                file: &decl.file,
                name: decl.name,
                body: None,
                provenance: &entity.src,
                body_provenance: None,
            }));
        }
        sites.sort_by(|left, right| (left.file, left.name).cmp(&(right.file, right.name)));
        Some(sites)
    }
}

impl<'a> SourceView<'a> {
    #[must_use]
    pub fn text(&self) -> &'a str {
        self.text
    }

    #[must_use]
    pub fn path(&self) -> &'a str {
        &self.model.tables.files[self.file].path
    }

    /// Returns evidence about the layers that can contribute spans to this file.
    #[must_use]
    pub fn coverage(&self) -> Coverage<'a> {
        let path = self.path();
        let scopes = self.model.file_scope(path).map_or_else(
            || self.model.all_scopes(),
            |scope| std::collections::BTreeSet::from([scope]),
        );
        self.model.coverage(
            &scopes,
            &[Layer::Base, Layer::Syntax, Layer::Calls],
            CoverageSlice {
                file: Some(path),
                observed: true,
                ..CoverageSlice::default()
            },
        )
    }

    /// Converts a line and column in the original source.
    ///
    /// # Errors
    ///
    /// Rejects nonexistent lines/columns and offsets inside a character.
    pub fn position(&self, line: u32, column: Column) -> Result<Position, PositionError> {
        let index = line as usize;
        let start = *self.line_starts.get(index).ok_or(PositionError::Line)?;
        let end = self
            .line_starts
            .get(index + 1)
            .map_or(self.text.len(), |next| next - 1);
        let text = &self.text[start..end];
        let byte = match column {
            Column::Utf8(col) => col as usize,
            Column::Scalar(col) => byte_at_units(text, col as usize, |_| 1)?,
            Column::Utf16(col) => byte_at_units(text, col as usize, char::len_utf16)?,
        };
        let prefix = text.get(..byte).ok_or(PositionError::Column)?;
        let limit = |_| PositionError::Limit;
        Ok(Position {
            line,
            utf8: u32::try_from(byte).map_err(limit)?,
            utf16: u32::try_from(prefix.encode_utf16().count()).map_err(limit)?,
            scalar: u32::try_from(prefix.chars().count()).map_err(limit)?,
            offset: start + byte,
        })
    }

    /// Converts a zero-based absolute byte offset, including the end-of-file position.
    ///
    /// # Errors
    ///
    /// Rejects offsets outside the source or inside a character.
    pub fn position_at_offset(&self, offset: usize) -> Result<Position, PositionError> {
        if offset > self.text.len() {
            return Err(PositionError::Offset);
        }
        let line = self.line_starts.partition_point(|start| *start <= offset) - 1;
        let column =
            u32::try_from(offset - self.line_starts[line]).map_err(|_| PositionError::Limit)?;
        self.position(
            u32::try_from(line).map_err(|_| PositionError::Limit)?,
            Column::Utf8(column),
        )
    }

    /// Checks and projects the snapshot's zero-based, end-exclusive UTF-8 byte range.
    ///
    /// # Errors
    ///
    /// Rejects reversed or invalid source positions.
    pub fn range(&self, range: Range) -> Result<SourceRange, PositionError> {
        if !ordered(range) {
            return Err(PositionError::Reversed);
        }
        let [line, column, end_line, end_column] = range.0;
        Ok(SourceRange {
            start: self.position(line, Column::Utf8(column))?,
            end: self.position(end_line, Column::Utf8(end_column))?,
        })
    }

    /// Returns the gap records associated with this verified file.
    pub fn gaps(&self) -> impl Iterator<Item = &'a GapRow> {
        let model = self.model;
        model.files[self.file]
            .gaps
            .iter()
            .map(|&id| &model.tables.gaps[id])
    }

    /// Returns the recorded source layers for the attached file.
    #[must_use]
    pub fn spans(&self) -> Vec<SourceSpan<'a>> {
        let model = self.model;
        let links = &model.files[self.file];
        let path = self.path();
        let mut spans = Vec::new();
        let mut add = |layer, recorded, provenance| {
            spans.push(SourceSpan {
                layer,
                recorded,
                anchor: self.range(recorded),
                provenance,
            });
        };
        for &id in &links.entities {
            let entity = &model.tables.entities[id];
            if let Some(def) = &entity.def {
                add(
                    SourceLayer::DefinitionName { entity },
                    def.name,
                    &entity.src,
                );
                if let Some(body) = def.body {
                    add(
                        SourceLayer::DefinitionBody { entity },
                        body,
                        def.body_src.as_deref().unwrap_or(&entity.src),
                    );
                }
            }
            for decl in entity
                .decls
                .iter()
                .flatten()
                .filter(|decl| decl.file == path)
            {
                add(SourceLayer::Declaration { entity }, decl.name, &entity.src);
            }
            if let Some(syntax) = model.entities[id]
                .syntax
                .map(|syntax| &model.tables.syntax[syntax])
            {
                let mut pending: Vec<_> = syntax.outline.iter().flatten().rev().collect();
                while let Some(node) = pending.pop() {
                    let layer = if node.k == OutlineKind::Opaque {
                        SourceLayer::Opaque { entity, node }
                    } else {
                        SourceLayer::Outline { entity, node }
                    };
                    add(layer, node.range, &syntax.src);
                    pending.extend(node.children.iter().flatten().rev());
                }
            }
        }
        for &id in &links.relations {
            let relation = &model.relations[id];
            let layer = SourceLayer::Relation {
                id: RelationId(id),
                kind: relation.rel,
                target: model.node_key(relation.to),
            };
            for site in relation
                .sites
                .iter()
                .flatten()
                .filter(|site| site.file() == path)
            {
                add(layer, site.range(), &relation.src);
            }
            for evidence in relation
                .evidence
                .iter()
                .flatten()
                .filter(|site| site.file.as_deref() == Some(path))
            {
                if let (Some(line), Some(col), Some([end_line, end_col])) =
                    (evidence.line, evidence.col, evidence.end)
                {
                    add(
                        layer,
                        Range::new(line, col, end_line, end_col),
                        &relation.src,
                    );
                }
            }
        }
        for gap in self.gaps() {
            let range = gap.range.or_else(|| {
                let anchor = gap.anchor.as_ref()?;
                if gap.gap != GapKind::UnresolvedRoot || anchor.file != path {
                    return None;
                }
                let col = anchor.col?;
                Some(Range::new(anchor.line, col, anchor.line, col))
            });
            if let Some(range) = range {
                add(SourceLayer::Gap(gap), range, &gap.src);
            }
        }
        spans.sort_by_key(|span| span.recorded);
        spans
    }

    /// Returns calls recorded at a line or point. Ranged evidence is available through `spans`.
    #[must_use]
    pub fn call_observations(&self) -> Vec<CallObservation<'a>> {
        let model = self.model;
        let path = self.path();
        let mut observations = Vec::new();
        for &id in &model.files[self.file].relations {
            let relation = &model.relations[id];
            for evidence in
                relation.evidence.iter().flatten().filter(|evidence| {
                    evidence.file.as_deref() == Some(path) && evidence.end.is_none()
                })
            {
                let Some(line) = evidence.line else { continue };
                let anchor = self
                    .position(line, Column::Utf8(evidence.col.unwrap_or(0)))
                    .map(|point| {
                        if evidence.col.is_some() {
                            CallAnchor::Point(point)
                        } else {
                            CallAnchor::Line(line)
                        }
                    });
                observations.push(CallObservation {
                    relation: RelationId(id),
                    target: model.node_key(relation.to),
                    evidence,
                    provenance: &relation.src,
                    anchor,
                });
            }
        }
        observations.sort_by_key(|item| (item.evidence.line, item.evidence.col));
        observations
    }

    /// Finds innermost applicable spans, preferring a name over a body of the same extent.
    ///
    /// # Errors
    ///
    /// Rejects invalid source positions.
    pub fn entity_at(&self, line: u32, col: Column) -> Result<Vec<PointMatch<'a>>, PositionError> {
        let point = self.position(line, col)?;
        let matches = |range: Range| {
            let coordinate = (point.line, point.utf8);
            (range.start() <= coordinate && coordinate < range.end())
                .then(|| self.range(range).ok())
                .flatten()
        };
        let mut candidates = Vec::new();
        for &id in &self.model.files[self.file].entities {
            let entity = &self.model.tables.entities[id];
            if let Some(def) = &entity.def {
                if let Some(range) = matches(def.name) {
                    candidates.push((id, range, false));
                }
                if let Some(range) = def.body.and_then(matches) {
                    candidates.push((id, range, true));
                }
            }
            for decl in entity
                .decls
                .iter()
                .flatten()
                .filter(|decl| decl.file == self.path())
            {
                if let Some(range) = matches(decl.name) {
                    candidates.push((id, range, false));
                }
            }
        }
        // Later starts and earlier ends come first, with names before bodies of equal extent.
        candidates.sort_by_key(|(_, range, is_body)| {
            (
                std::cmp::Reverse(range.start.offset),
                range.end.offset,
                *is_body,
            )
        });
        let mut innermost = Vec::new();
        let mut smallest_end = usize::MAX;
        let mut retained_extent = None;
        for (id, range, is_body) in candidates {
            let extent = (range.start.offset, range.end.offset, is_body);
            if extent.1 < smallest_end || retained_extent == Some(extent) {
                innermost.push((id, range));
                smallest_end = extent.1;
                retained_extent = Some(extent);
            }
        }
        innermost.sort_by_key(|(id, range)| {
            (
                &self.model.tables.entities[*id].key,
                range.start.offset,
                range.end.offset,
            )
        });
        Ok(innermost
            .into_iter()
            .map(|(id, range)| PointMatch {
                entity: &self.model.tables.entities[id],
                breadcrumb: self.model.breadcrumb(id),
                range,
            })
            .collect())
    }
}

fn byte_at_units(
    text: &str,
    column: usize,
    width: impl Fn(char) -> usize,
) -> Result<usize, PositionError> {
    let mut units = 0;
    for (byte, ch) in text.char_indices() {
        if units == column {
            return Ok(byte);
        }
        units += width(ch);
        if units > column {
            return Err(PositionError::Column);
        }
    }
    if units == column {
        Ok(text.len())
    } else {
        Err(PositionError::Column)
    }
}

fn line_starts(bytes: &[u8]) -> Vec<usize> {
    std::iter::once(0)
        .chain(
            bytes
                .iter()
                .enumerate()
                .filter_map(|(index, byte)| (*byte == b'\n').then_some(index + 1)),
        )
        .collect()
}
