use std::sync::Arc;

use crate::dto::{DisplayMessage as M, LimitName};
use gosanja_schema::snapshot::Manifest;
use gosanja_viewer_model::{
    Column, Limits, LoadErrorKind, SnapshotBuilder, SnapshotModel, Table, VerifiedSource,
};
use tsify::{Ts, Tsify};
use wasm_bindgen::prelude::*;

use crate::dto::{Problem, Request, View};
use crate::query;
use crate::source::{Attachment, SourceEvidence, SourceMarkers, SourceRequest};
use crate::structure_view::{self, StructureCache, StructureReply, StructureRequest};

#[wasm_bindgen]
#[derive(Debug, Default)]
pub struct Session {
    builder: Option<SnapshotBuilder>,
    model: Option<Arc<SnapshotModel>>,
    structure: Option<StructureCache>,
    attachment: Option<Attachment>,
    bytes: usize,
}

#[wasm_bindgen]
impl Session {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn begin(&mut self, manifest: &[u8]) -> Result<(), JsValue> {
        *self = Self::default();
        let limits = Limits::default();
        self.builder = Some(SnapshotBuilder::begin(manifest, limits).map_err(|error| {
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
        builder.read_table(table, bytes).map_err(|error| {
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
        let builder = self.builder.take().ok_or_else(no_builder)?;
        self.model = Some(Arc::new(
            builder.finish().map_err(|error| Problem::load(&error))?,
        ));
        self.structure = None;
        Ok(())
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
        let snapshot = self.model.as_ref().ok_or_else(no_snapshot)?;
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

    fn model(&self) -> Result<&SnapshotModel, Problem> {
        self.model.as_deref().ok_or_else(no_snapshot)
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
