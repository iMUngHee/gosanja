use std::sync::Arc;

use crate::dto::{DisplayMessage as M, LimitName};
use gosanja_schema::snapshot::Manifest;
use gosanja_viewer_model::structure::summary::{
    PolicyAttachment, PolicyAvailability, ReportedSnapshot, ReportedSnapshotBuilder,
};
use gosanja_viewer_model::{
    Column, Limits, LoadErrorKind, SnapshotBuilder, SnapshotModel, Table, VerifiedSource,
};
use serde::Serialize;
use tsify::{Ts, Tsify};
use wasm_bindgen::prelude::*;

use crate::dto::{Problem, Request, View};
use crate::map_view::{self, MapReply, MapRequest};
use crate::query;
use crate::source::{Attachment, SourceEvidence, SourceMarkers, SourceRequest};
use crate::structure_view::{self, StructureCache, StructureReply, StructureRequest};
use crate::summary_view::{self, SummaryReply, SummaryRequest};

#[wasm_bindgen]
#[derive(Debug, Default)]
pub struct Session {
    builder: Option<GraphBuilder>,
    model: Option<LoadedGraph>,
    structure: Option<StructureCache>,
    attachment: Option<Attachment>,
    bytes: usize,
}

#[derive(Debug)]
enum GraphBuilder {
    Plain(SnapshotBuilder),
    WithReport(ReportedSnapshotBuilder),
}

#[derive(Debug)]
enum LoadedGraph {
    Plain(Arc<SnapshotModel>),
    WithReport(Box<ReportedSnapshot>),
}

#[derive(Debug, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PolicyState {
    Absent,
    Verified { rules: Vec<String> },
    Unavailable { reason: String },
}

#[wasm_bindgen]
impl Session {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn begin(&mut self, manifest: &[u8]) -> Result<(), JsValue> {
        self.begin_graph(manifest, false)
    }

    /// Starts graph intake in the member order used by the report identity.
    pub fn begin_reported(&mut self, manifest: &[u8]) -> Result<(), JsValue> {
        self.begin_graph(manifest, true)
    }

    fn begin_graph(&mut self, manifest: &[u8], reported: bool) -> Result<(), JsValue> {
        *self = Self::default();
        let limits = Limits::default();
        let builder = if reported {
            ReportedSnapshotBuilder::begin(manifest, limits).map(GraphBuilder::WithReport)
        } else {
            SnapshotBuilder::begin(manifest, limits).map(GraphBuilder::Plain)
        };
        self.builder = Some(builder.map_err(|error| {
            if error.kind == LoadErrorKind::Limit {
                if manifest.len() > limits.snapshot_bytes.min(limits.table_bytes) {
                    return Problem::limit(
                        error.file,
                        LimitName::ManifestBytes,
                        limits.table_bytes as u64,
                        manifest.len() as u64,
                    );
                }
                if let Ok(manifest) = serde_json::from_slice::<Manifest>(manifest) {
                    let counts = manifest.counts;
                    let observed = [
                        counts.files,
                        counts.entities,
                        counts.externals,
                        counts.targets,
                        counts.relations,
                        counts.syntax,
                        counts.gaps,
                    ]
                    .into_iter()
                    .map(u128::from)
                    .sum::<u128>();
                    let mut problem = Problem::limit(
                        error.file,
                        LimitName::SnapshotRecords,
                        u64::from(limits.records),
                        0,
                    );
                    if let Some(limit) = &mut problem.limit {
                        limit.observed = observed.to_string();
                        limit.excess = observed
                            .saturating_sub(u128::from(limits.records))
                            .to_string();
                    }
                    return problem;
                }
            }
            Problem::load(&error)
        })?);
        self.bytes = manifest.len();
        Ok(())
    }

    pub fn read_table(&mut self, name: &str, bytes: &[u8]) -> Result<(), JsValue> {
        let table = Table::ALL
            .into_iter()
            .find(|table| table.file_name() == name)
            .ok_or_else(|| Problem::new("table-order", M::UnknownTable))?;
        let builder = self.builder.as_mut().ok_or_else(no_builder)?;
        let result = match builder {
            GraphBuilder::Plain(builder) => builder.read_table(table, bytes),
            GraphBuilder::WithReport(builder) => builder.read_table(table, Some(bytes)),
        };
        result.map_err(|error| {
            if error.kind == LoadErrorKind::Limit {
                let mut problem =
                    table_limit(Limits::default(), name, self.bytes, bytes, error.line);
                problem.line = error.line;
                return problem;
            }
            Problem::load(&error)
        })?;
        self.bytes += bytes.len();
        Ok(())
    }

    pub fn finish(&mut self) -> Result<(), JsValue> {
        self.finish_graph(PolicyAttachment::default())
    }

    /// Publishes the graph after checking the policy evidence against its input identities.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives the JavaScript byte arrays"
    )]
    pub fn finish_reported(
        &mut self,
        descriptor: Option<Vec<u8>>,
        report: Option<Vec<u8>>,
        policy: Option<Vec<u8>>,
    ) -> Result<(), JsValue> {
        if !matches!(self.builder, Some(GraphBuilder::WithReport(_))) {
            return Err(no_builder().into());
        }
        self.finish_graph(PolicyAttachment {
            descriptor: descriptor.as_deref(),
            report: report.as_deref(),
            policy: policy.as_deref(),
        })
    }

    fn finish_graph(&mut self, attachment: PolicyAttachment<'_>) -> Result<(), JsValue> {
        let builder = self.builder.take().ok_or_else(no_builder)?;
        self.model = Some(
            match builder {
                GraphBuilder::Plain(builder) => builder
                    .finish()
                    .map(|graph| LoadedGraph::Plain(Arc::new(graph))),
                GraphBuilder::WithReport(builder) => builder
                    .finish(attachment)
                    .map(|graph| LoadedGraph::WithReport(Box::new(graph))),
            }
            .map_err(|error| Problem::load(&error))?,
        );
        self.structure = None;
        Ok(())
    }

    pub fn policy_state(&self) -> Result<Ts<PolicyState>, JsValue> {
        let state = match self.model.as_ref().ok_or_else(no_snapshot)? {
            LoadedGraph::Plain(_) => PolicyState::Absent,
            LoadedGraph::WithReport(snapshot) => match snapshot.policy_availability() {
                PolicyAvailability::Absent => PolicyState::Absent,
                PolicyAvailability::Verified => PolicyState::Verified {
                    rules: snapshot.policy_rule_names().map(str::to_owned).collect(),
                },
                PolicyAvailability::Unavailable(error) => PolicyState::Unavailable {
                    reason: format!("{error:?}"),
                },
            },
        };
        state.into_ts().map_err(|error| {
            Problem::new("binding", M::BindingFailed)
                .with_diagnostic(error.to_string())
                .into()
        })
    }

    /// Reads a Summary from this accepted snapshot.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the WASM ABI receives a JavaScript value"
    )]
    pub fn summary(&self, request: Ts<SummaryRequest>) -> Result<Ts<SummaryReply>, JsValue> {
        self.summary_reply(None, &request)
    }

    /// Borrows both accepted sessions for one query. Neither handle is retained.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the WASM ABI receives a JavaScript value"
    )]
    pub fn summary_compare(
        &self,
        previous: &Self,
        request: Ts<SummaryRequest>,
    ) -> Result<Ts<SummaryReply>, JsValue> {
        self.summary_reply(Some(previous), &request)
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives the JavaScript value"
    )]
    pub fn map(&self, request: Ts<MapRequest>) -> Result<Ts<MapReply>, JsValue> {
        let request = request.to_rust().map_err(|error| {
            Problem::new("request", M::InvalidRequest).with_diagnostic(error.to_string())
        })?;
        let reported = match &self.model {
            Some(LoadedGraph::WithReport(snapshot)) => Some(snapshot.as_ref()),
            _ => None,
        };
        map_view::project(self.model()?, reported, &request)
            .map_err(|error| {
                Problem::new("map", M::InvalidRequest).with_diagnostic(error.to_string())
            })?
            .into_ts()
            .map_err(|error| {
                Problem::new("binding", M::BindingFailed)
                    .with_diagnostic(error.to_string())
                    .into()
            })
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives a JavaScript value"
    )]
    pub fn query(&self, request: Ts<Request>) -> Result<Ts<View>, JsValue> {
        let request = request.to_rust().map_err(|error| {
            Problem::new("request", M::InvalidRequest).with_diagnostic(error.to_string())
        })?;
        query::view(self.model()?, &request)?
            .into_ts()
            .map_err(|error| {
                Problem::new("binding", M::BindingFailed)
                    .with_diagnostic(error.to_string())
                    .into()
            })
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives a JavaScript value"
    )]
    pub fn structure(
        &mut self,
        request: Ts<StructureRequest>,
    ) -> Result<Ts<StructureReply>, JsValue> {
        let request = request.to_rust().map_err(|error| {
            Problem::new("request", M::InvalidRequest).with_diagnostic(error.to_string())
        })?;
        let Some(LoadedGraph::Plain(snapshot)) = &self.model else {
            return Err(no_snapshot().into());
        };
        structure_view::project(snapshot, &mut self.structure, request)?
            .into_ts()
            .map_err(|error| {
                Problem::new("binding", M::BindingFailed)
                    .with_diagnostic(error.to_string())
                    .into()
            })
    }

    pub fn attach_source(&mut self, path: String, bytes: Vec<u8>) -> Result<(), JsValue> {
        self.attachment = None;
        let verified = self.verify(path, bytes)?;
        self.attachment = Some(Attachment(verified));
        Ok(())
    }

    pub fn source_markers(&self, hide_tests: bool) -> Result<Ts<SourceMarkers>, JsValue> {
        self.attachment
            .as_ref()
            .ok_or_else(|| Problem::new("source", M::AttachSource))?
            .markers(self.model()?, hide_tests)?
            .into_ts()
            .map_err(|error| {
                Problem::new("binding", M::BindingFailed)
                    .with_diagnostic(error.to_string())
                    .into()
            })
    }

    pub fn source_lines(
        &self,
        path: String,
        bytes: Vec<u8>,
        lines: &[u32],
    ) -> Result<Vec<String>, JsValue> {
        let verified = self.verify(path, bytes)?;
        let source = self
            .model()?
            .verified_source(&verified)
            .map_err(Problem::from)?;
        Ok(lines
            .iter()
            .map(|&line| {
                let Ok(position) = source.position(line, Column::Utf8(0)) else {
                    return String::new();
                };
                let rest = &source.text()[position.offset..];
                rest.split_once('\n')
                    .map_or(rest, |(line, _)| line.strip_suffix('\r').unwrap_or(line))
                    .to_owned()
            })
            .collect())
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives a JavaScript value"
    )]
    pub fn source_evidence(
        &self,
        request: Ts<SourceRequest>,
    ) -> Result<Ts<SourceEvidence>, JsValue> {
        let request = request.to_rust().map_err(|error| {
            Problem::new("request", M::InvalidRequest).with_diagnostic(error.to_string())
        })?;
        let source = self
            .attachment
            .as_ref()
            .ok_or_else(|| Problem::new("source", M::AttachSource))?;
        source
            .evidence(self.model()?, &request)?
            .into_ts()
            .map_err(|error| {
                Problem::new("binding", M::BindingFailed)
                    .with_diagnostic(error.to_string())
                    .into()
            })
    }

    pub fn bundled_sources(
        &self,
        descriptor: &[u8],
    ) -> Result<Ts<crate::bundle::Originals>, JsValue> {
        let members = self
            .model()?
            .bundled_sources(descriptor)
            .map_err(|error| crate::bundle::archive_problem(error.to_string()))?;
        crate::bundle::Originals {
            files: members
                .into_iter()
                .map(|(name, size)| crate::bundle::Original {
                    name,
                    size: u32::try_from(size).expect("admitted source size"),
                })
                .collect(),
        }
        .into_ts()
        .map_err(|error| crate::bundle::archive_problem(error.to_string()).into())
    }

    pub fn bundled_source(
        &self,
        path: &str,
    ) -> Result<Option<Ts<crate::bundle::Original>>, JsValue> {
        self.model()?
            .bundled_source(path)
            .map(|(name, size)| crate::bundle::Original { name, size }.into_ts())
            .transpose()
            .map_err(|error| crate::bundle::archive_problem(error.to_string()).into())
    }

    pub fn detach_source(&mut self) {
        self.attachment = None;
    }
}

impl Session {
    fn verify(&self, path: String, bytes: Vec<u8>) -> Result<VerifiedSource, Problem> {
        if bytes.len() > Limits::default().source_bytes {
            return Err(Problem::limit(
                &path,
                LimitName::SourceBytes,
                Limits::default().source_bytes as u64,
                bytes.len() as u64,
            ));
        }
        self.model()?
            .verify_source(path.clone(), bytes)
            .map_err(|error| {
                let mut problem = Problem::from(error);
                problem.file = Some(path);
                problem
            })
    }

    fn summary_reply(
        &self,
        previous: Option<&Self>,
        request: &Ts<SummaryRequest>,
    ) -> Result<Ts<SummaryReply>, JsValue> {
        let request = request.to_rust().map_err(|error| {
            Problem::new("request", M::InvalidRequest).with_diagnostic(error.to_string())
        })?;
        let before = previous
            .map(|session| Ok::<_, Problem>((session.model()?, session.reported())))
            .transpose()?;
        summary_view::project(self.model()?, self.reported(), before, &request)
            .map_err(|error| {
                Problem::new("summary", M::InvalidRequest).with_diagnostic(error.to_string())
            })?
            .into_ts()
            .map_err(|error| {
                Problem::new("binding", M::BindingFailed)
                    .with_diagnostic(error.to_string())
                    .into()
            })
    }

    fn reported(&self) -> Option<&ReportedSnapshot> {
        match &self.model {
            Some(LoadedGraph::WithReport(snapshot)) => Some(snapshot),
            _ => None,
        }
    }

    fn model(&self) -> Result<&SnapshotModel, Problem> {
        match self.model.as_ref().ok_or_else(no_snapshot)? {
            LoadedGraph::Plain(snapshot) => Ok(snapshot),
            LoadedGraph::WithReport(snapshot) => Ok(snapshot.snapshot()),
        }
    }
}

fn no_builder() -> Problem {
    Problem::new("snapshot", M::BeginSnapshot)
}

fn no_snapshot() -> Problem {
    Problem::new("snapshot", M::SnapshotRequired)
}

fn table_limit(
    limits: Limits,
    name: &str,
    previous: usize,
    bytes: &[u8],
    line: Option<usize>,
) -> Problem {
    let total = previous as u64 + bytes.len() as u64;
    if bytes.len() > limits.table_bytes {
        return Problem::limit(
            name,
            LimitName::TableBytes,
            limits.table_bytes as u64,
            bytes.len() as u64,
        );
    }
    if total > limits.snapshot_bytes as u64 {
        return Problem::limit(
            name,
            LimitName::SnapshotBytes,
            limits.snapshot_bytes as u64,
            total,
        );
    }
    if let Some(line) = line {
        let len = bytes
            .split(|byte| *byte == b'\n')
            .nth(line.saturating_sub(1))
            .map_or(0, <[u8]>::len);
        if len > limits.record_bytes {
            return Problem::limit(
                name,
                LimitName::RecordBytes,
                limits.record_bytes as u64,
                len as u64,
            );
        }
    }
    let maximum = u64::from(limits.records);
    let mut problem = Problem::limit(name, LimitName::SnapshotRecords, maximum, maximum + 1);
    if let Some(hit) = &mut problem.limit {
        hit.at_least = true;
    }
    problem
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limit_diagnostics_keep_units_and_exact_overage() {
        let limits = Limits {
            snapshot_bytes: 20,
            table_bytes: 14,
            record_bytes: 4,
            records: 3,
            ..Limits::default()
        };
        let file = "entities.jsonl";
        for (previous, bytes, line, name, excess, at_least) in [
            (
                0,
                &b"012345678901234"[..],
                None,
                LimitName::TableBytes,
                "1",
                false,
            ),
            (
                10,
                &b"01234567890"[..],
                None,
                LimitName::SnapshotBytes,
                "1",
                false,
            ),
            (
                6,
                &b"{}\n0123456789\n"[..],
                Some(2),
                LimitName::RecordBytes,
                "6",
                false,
            ),
            (
                0,
                &b"0123\n0123\n"[..],
                Some(2),
                LimitName::SnapshotRecords,
                "1",
                true,
            ),
        ] {
            let problem = table_limit(limits, file, previous, bytes, line);
            let hit = problem.limit.unwrap();
            assert_eq!(hit.name, name);
            assert_eq!(hit.excess, excess);
            assert_eq!(hit.at_least, at_least);
        }
    }
}
