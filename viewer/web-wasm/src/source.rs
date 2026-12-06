use crate::dto::DisplayMessage as M;
use gosanja_schema::position::Range;
use gosanja_viewer_model::{
    Column, Limits, SnapshotModel, SourceLayer, SourceView, VerifiedSource, diff::TestView,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

use crate::dto::{
    CoverageInfo, DisplayText, LimitName, Location, LocationKind, Problem, Route, Row,
};

#[derive(Debug)]
pub(crate) struct Attachment(pub VerifiedSource);

#[derive(Debug, Deserialize, Tsify)]
pub struct SourceRequest {
    pub focus: Option<Location>,
    pub inspect: Option<SourcePoint>,
}

#[derive(Debug, Deserialize, Tsify)]
pub struct SourcePoint {
    pub line: u32,
    pub utf16: u32,
}

#[derive(Debug, Serialize, Tsify)]
pub struct SourceEvidence {
    pub coverage: CoverageInfo,
    pub recorded_lines: u64,
    pub matches: Vec<Row>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indexed_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recorded_language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor: Option<VisualAnchor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor_error: Option<crate::dto::DisplayMessage>,
}

#[derive(Clone, Debug, Serialize, Tsify)]
pub struct VisualAnchor {
    pub line: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub utf16: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<[u32; 2]>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct SourceLinePreviews {
    pub snippets: Vec<Option<String>>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct SourceMarkers {
    pub rows: Vec<Row>,
}

pub(crate) fn verify(
    model: &SnapshotModel,
    path: String,
    bytes: Vec<u8>,
) -> Result<VerifiedSource, Problem> {
    let limit = Limits::default().source_bytes;
    if bytes.len() > limit {
        return Err(Problem::limit(
            &path,
            LimitName::SourceBytes,
            limit as u64,
            bytes.len() as u64,
        ));
    }
    model.verify_source(path.clone(), bytes).map_err(|error| {
        let mut problem = Problem::from(error);
        problem.file = Some(path);
        problem
    })
}

pub(crate) fn lines(
    model: &SnapshotModel,
    verified: &VerifiedSource,
    lines: &[u32],
) -> Result<SourceLinePreviews, Problem> {
    let source = model.verified_source(verified).map_err(Problem::from)?;
    let snippets = lines
        .iter()
        .map(|&line| {
            let position = source.position(line, Column::Utf8(0)).ok()?;
            let rest = &source.text()[position.offset..];
            Some(
                rest.split_once('\n')
                    .map_or(rest, |(line, _)| line.strip_suffix('\r').unwrap_or(line))
                    .to_owned(),
            )
        })
        .collect();
    Ok(SourceLinePreviews { snippets })
}

impl Attachment {
    pub fn markers(
        &self,
        model: &SnapshotModel,
        hide_tests: bool,
    ) -> Result<SourceMarkers, Problem> {
        let source = model.verified_source(&self.0).map_err(Problem::from)?;
        let path = source.path();
        let visibility = model.test_visibility(if hide_tests {
            TestView::HideTests
        } else {
            TestView::Include
        });
        let mut rows = Vec::new();
        for span in source.spans() {
            let line = span.recorded.start().0;
            if span.anchor.is_err() || !visibility.includes_position(path, Some(line)) {
                continue;
            }
            let (mut row, kind) = match span.layer {
                SourceLayer::DefinitionName { entity }
                    if visibility.includes_entity(&entity.key) =>
                {
                    (
                        Row::link(
                            DisplayText::recorded(&entity.name),
                            Route::Entity {
                                key: entity.key.clone(),
                            },
                        ),
                        LocationKind::Definition,
                    )
                }
                SourceLayer::Relation { id, .. } if visibility.includes_relation(id) => {
                    (Row::new(M::Reference), LocationKind::Reference)
                }
                _ => continue,
            };
            row.location = Some(Location::range(path, span.recorded).with_kind(kind));
            rows.push(row);
        }
        for gap in source.gaps() {
            let Some(location) = Location::gap(gap) else {
                continue;
            };
            if location.file != path
                || !visibility.includes_gap(gap)
                || !visibility.includes_position(path, Some(location.line))
            {
                continue;
            }
            let Ok(display) = resolve_anchor(&source, &location) else {
                continue;
            };
            let mut row = Row::new(M::Gap).with_provenance(&gap.src);
            row.gap_kind = Some(crate::dto::word(gap.gap));
            row.gap_info = Some(gap.into());
            row.gap_display = Some(display);
            row.location = Some(location);
            rows.push(row);
        }
        for observation in source.call_observations() {
            let site = observation.evidence;
            let Some(line) = site.line else { continue };
            if observation.anchor.is_ok()
                && visibility.includes_relation(observation.relation)
                && visibility.includes_position(path, Some(line))
            {
                let mut row = Row::new(M::Reference);
                row.location = Some(Location {
                    file: path.into(),
                    line,
                    column: site.col,
                    end: site.end,
                    kind: Some(LocationKind::Reference),
                });
                rows.push(row);
            }
        }
        Ok(SourceMarkers { rows })
    }

    pub fn evidence(
        &self,
        model: &SnapshotModel,
        request: &SourceRequest,
    ) -> Result<SourceEvidence, Problem> {
        let source = model.verified_source(&self.0).map_err(Problem::from)?;
        let anchor = request
            .focus
            .as_ref()
            .map(|focus| resolve_anchor(&source, focus))
            .transpose();
        let (anchor, anchor_error) = match anchor {
            Ok(anchor) => (anchor, None),
            Err(error) => (None, Some(*error.message)),
        };
        let matches = request.inspect.as_ref().map_or(Ok(Vec::new()), |point| {
            source
                .entity_at(point.line, Column::Utf16(point.utf16))
                .map(|matches| {
                    matches
                        .into_iter()
                        .map(|entry| {
                            let path = entry
                                .breadcrumb
                                .iter()
                                .map(|row| row.name.as_str())
                                .collect::<Vec<_>>()
                                .join(" › ");
                            Row::link(
                                DisplayText::recorded(&entry.entity.name),
                                Route::Entity {
                                    key: entry.entity.key.clone(),
                                },
                            )
                            .with_detail(DisplayText::recorded(path))
                        })
                        .collect()
                })
                .map_err(Problem::from)
        })?;
        let indexed_by = model.file_adapter(source.path()).map(str::to_owned);
        let recorded_language = indexed_by
            .as_ref()
            .and_then(|_| model.file_row(source.path())?.language.clone());
        Ok(SourceEvidence {
            coverage: source.coverage().into(),
            recorded_lines: model.file_row(source.path()).map_or(0, |row| row.lines),
            matches,
            indexed_by,
            recorded_language,
            anchor,
            anchor_error,
        })
    }
}

fn resolve_anchor(source: &SourceView<'_>, focus: &Location) -> Result<VisualAnchor, Problem> {
    if focus.file != source.path() {
        return Err(Problem::new("position", M::PositionOtherFile));
    }
    let fail = |error: gosanja_viewer_model::PositionError| Problem::from(error);
    let start = source
        .position(focus.line, Column::Utf8(focus.column.unwrap_or(0)))
        .map_err(fail)?;
    let end = match (focus.column, focus.end) {
        (Some(column), Some([end_line, end_column])) => Some(
            source
                .range(Range([focus.line, column, end_line, end_column]))
                .map_err(fail)?
                .end,
        ),
        _ => None,
    };
    Ok(VisualAnchor {
        line: focus.line,
        utf16: focus.column.map(|_| start.utf16),
        end: end.map(|position| [position.line, position.utf16]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::Request;
    use gosanja_viewer_model::{SnapshotBuilder, Table};

    #[test]
    fn source_evidence_keeps_crlf_astral_points_and_eof_in_native_bindings() {
        let bytes = "alpha🦀x\r\nz\n".as_bytes();
        let manifest = serde_json::json!({
            "format":"gosanja-snapshot","schema":"0.9","tool":{"name":"fixture","version":"1"},
            "project":{"name":"source attachment"},
            "scopes":[{"path":".","indexers":[],"layers":{"base":"present","syntax":"absent","calls":"absent","build":"absent"},"builds":[]}],
            "counts":{"files":1,"entities":0,"externals":0,"relations":0,"syntax":0,"gaps":0,"targets":0,"dropped_local_references":0}
        });
        let file = serde_json::json!({
            "path":"unicode.rs","bytes":bytes.len(),"lines":2,
            "sha256":"6bbc347502e4e600929d86f46bfbae8f3e151b289fcfdd3a28cc4140f6832299"
        });
        let file_table = format!("{file}\n");
        let mut builder =
            SnapshotBuilder::begin(&serde_json::to_vec(&manifest).unwrap(), Limits::default())
                .unwrap();
        for table in Table::ALL {
            let records = if table == Table::Files {
                file_table.as_bytes()
            } else {
                &[]
            };
            builder.read_table(table, records).unwrap();
        }
        let model = builder.finish().unwrap();
        let attachment = Attachment(
            model
                .verify_source("unicode.rs".into(), bytes.to_vec())
                .unwrap(),
        );
        let evidence = |line, column, end| {
            attachment
                .evidence(
                    &model,
                    &SourceRequest {
                        focus: Some(Location {
                            file: "unicode.rs".into(),
                            line,
                            column,
                            end,
                            kind: Some(LocationKind::Reference),
                        }),
                        inspect: None,
                    },
                )
                .unwrap()
        };
        let marked = evidence(0, Some(9), Some([0, 10])).anchor.unwrap();
        assert_eq!(marked.utf16, Some(7));
        assert_eq!(marked.end, Some([0, 8]));
        assert_eq!(evidence(1, None, None).anchor.unwrap().utf16, None);
        assert_eq!(evidence(2, Some(0), None).anchor.unwrap().line, 2);
        assert!(evidence(0, Some(6), None).anchor_error.is_some());
        assert!(evidence(3, Some(0), None).anchor_error.is_some());

        let query = |route| {
            crate::query::view(
                &model,
                &Request {
                    route,
                    target: None,
                    hide_tests: false,
                    offset: 0,
                },
            )
            .unwrap()
        };
        let view = query(Route::Files {
            directory: String::new(),
        });
        assert_eq!(view.total, Some(1));
        assert_eq!(view.rows[0].label, DisplayText::recorded("unicode.rs"));
        let detail = query(Route::File {
            path: "unicode.rs".into(),
        });
        assert_eq!(detail.title, DisplayText::recorded("unicode.rs"));
        assert_eq!(detail.total, Some(0));
    }
}
