//! Owns the two source models and the admitted comparison.

use crate::bundle::{Original, Originals, archive_problem};
use crate::compare_map_view::{
    self, PairedDirectionEvidence, PairedDirectionEvidenceRequest, PairedMapReply, PairedMapRequest,
};
use crate::compare_view::{self, CompareAnchor, CompareRequest, CompareSide, CompareView};
use crate::dto::{DisplayMessage as M, Problem, Request, View};
use crate::map_view::{self, MapReply, MapRequest};
use crate::source::{self, Attachment, SourceEvidence, SourceMarkers, SourceRequest};
use crate::summary_view::{self, SummaryReply, SummaryRequest};
use gosanja_schema::bundle::{ComparisonDescriptor, ComparisonSide as BundleSide};
use gosanja_schema::position::Range;
use gosanja_schema::snapshot::{EntityRow, FileRow, RefRole};
use gosanja_viewer_model::{
    Limits, SnapshotBuilder, SnapshotModel, Table,
    bundle::ComparisonDiffIdentity,
    diff::{
        ClusterDependency, DiffBuilder, DiffModel, DiffOptions, DiffTable, ModuleProfile,
        ModuleRule, TestPath, VisibilityRule,
    },
    structure::summary::{
        PolicyAttachment, PolicyAvailability, ReportedSnapshot, ReportedSnapshotBuilder,
    },
};
use serde::Deserialize;
use tsify::{Ts, Tsify};
use wasm_bindgen::prelude::*;

#[derive(Debug, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum CompareBundle {
    Old,
    New,
    Diff,
}

#[derive(Debug, Default, Deserialize, Tsify)]
#[serde(default)]
pub struct CompareProfile {
    rules: Vec<CompareModuleRule>,
    allowed_dependencies: Option<Vec<CompareClusterDependency>>,
    visibility: Vec<CompareVisibilityRule>,
    test_paths: Vec<CompareTestPath>,
}

#[derive(Debug, Deserialize, Tsify)]
struct CompareModuleRule {
    path: String,
    prefix: bool,
    module: String,
    cluster: String,
}

#[derive(Debug, Deserialize, Tsify)]
struct CompareClusterDependency {
    from: String,
    to: String,
    test_only: bool,
}

#[derive(Debug, Deserialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum CompareVisibilityRule {
    Written {
        token: String,
        entity_kind: Option<String>,
        public: bool,
    },
    Inherited {
        child_kind: String,
        parent_kind: String,
        parent_token: String,
        public: bool,
    },
}

#[derive(Debug, Deserialize, Tsify)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
enum CompareTestPath {
    DirectoryComponent(String),
    FileName(String),
}

impl From<CompareProfile> for DiffOptions {
    fn from(value: CompareProfile) -> Self {
        Self {
            modules: ModuleProfile {
                rules: value
                    .rules
                    .into_iter()
                    .map(|rule| ModuleRule {
                        path: rule.path,
                        prefix: rule.prefix,
                        module: rule.module,
                        cluster: rule.cluster,
                    })
                    .collect(),
                allowed_dependencies: value.allowed_dependencies.map(|values| {
                    values
                        .into_iter()
                        .map(|rule| ClusterDependency {
                            from: rule.from,
                            to: rule.to,
                            test_only: rule.test_only,
                        })
                        .collect()
                }),
            },
            visibility: value
                .visibility
                .into_iter()
                .map(|rule| match rule {
                    CompareVisibilityRule::Written {
                        token,
                        entity_kind,
                        public,
                    } => VisibilityRule::Written {
                        token,
                        kind: entity_kind,
                        public,
                    },
                    CompareVisibilityRule::Inherited {
                        child_kind,
                        parent_kind,
                        parent_token,
                        public,
                    } => VisibilityRule::Inherited {
                        child_kind,
                        parent_kind,
                        parent_token,
                        public,
                    },
                })
                .collect(),
            test_paths: value
                .test_paths
                .into_iter()
                .map(|rule| match rule {
                    CompareTestPath::DirectoryComponent(value) => {
                        TestPath::DirectoryComponent(value)
                    }
                    CompareTestPath::FileName(value) => TestPath::FileName(value),
                })
                .collect(),
        }
    }
}

#[derive(Debug, serde::Serialize, Tsify)]
pub struct CompareLocation {
    path: String,
    range: [u32; 4],
    body: Option<[u32; 4]>,
}

#[derive(Debug, serde::Serialize, Tsify)]
pub struct CompareLocations {
    items: Vec<CompareLocation>,
}

#[derive(Debug, Deserialize, Tsify)]
#[serde(rename_all = "snake_case")]
pub enum CompareAnchorScope {
    Definition,
    WholeFile,
}

impl CompareAnchorScope {
    fn matches(&self, anchor: &CompareAnchor, file: &FileRow) -> bool {
        let mut possible = false;
        let mut definite = false;
        for [start_line, start_column, end_line, end_column] in
            std::iter::once(anchor.name).chain(anchor.body)
        {
            if (start_line, start_column) != (0, 0) {
                continue;
            }
            let (line, column) = (u64::from(end_line), u64::from(end_column));
            definite |= line == file.lines && column == 0;
            // File metadata does not give the final column of a file without a trailing LF.
            if line + 1 == file.lines && column > 0 && line + column <= file.bytes {
                possible = true;
                definite |= line + column == file.bytes;
            }
        }
        match self {
            Self::Definition => !definite,
            Self::WholeFile => definite || possible,
        }
    }
}

#[derive(Debug, Deserialize, Tsify)]
pub struct CompareEvidenceSite {
    side: CompareSide,
    from: String,
    to: String,
    #[tsify(type = "string[]")]
    roles: Vec<RefRole>,
    path: String,
    range: [u32; 4],
}

#[derive(Debug)]
struct Comparison {
    snapshots: [ComparisonSnapshot; 2],
    diff: Option<DiffModel>,
}

#[derive(Debug)]
pub(crate) enum ComparisonSnapshot {
    Plain(Box<SnapshotModel>),
    Reported(Box<ReportedSnapshot>),
}

impl ComparisonSnapshot {
    pub(crate) fn model(&self) -> &SnapshotModel {
        match self {
            Self::Plain(snapshot) => snapshot,
            Self::Reported(snapshot) => snapshot.snapshot(),
        }
    }

    fn report(&self) -> Option<&ReportedSnapshot> {
        match self {
            Self::Plain(_) => None,
            Self::Reported(report) => Some(report.as_ref()),
        }
    }
}

#[derive(Debug)]
struct BundleIntake {
    descriptor: Option<ComparisonDescriptor>,
    diff_identity: ComparisonDiffIdentity,
    builders: [Option<ReportedSnapshotBuilder>; 2],
    checked: [Option<Box<ReportedSnapshot>>; 2],
}

impl BundleIntake {
    fn checked_snapshots(self) -> Result<[ComparisonSnapshot; 2], Problem> {
        let [old, new] = self.checked;
        Ok([
            ComparisonSnapshot::Reported(old.ok_or_else(not_begun)?),
            ComparisonSnapshot::Reported(new.ok_or_else(not_begun)?),
        ])
    }

    fn read(&mut self, side: usize, file: &str, bytes: &[u8]) -> Result<(), Problem> {
        let builder = &mut self.builders[side];
        if file == "manifest.json" && builder.is_none() && self.checked[side].is_none() {
            *builder = Some(
                ReportedSnapshotBuilder::begin(bytes, Limits::default())
                    .map_err(|error| Problem::load(&error))?,
            );
            return Ok(());
        }
        let table = Table::ALL
            .into_iter()
            .find(|table| table.file_name() == file)
            .ok_or_else(unknown_table)?;
        builder
            .as_mut()
            .ok_or_else(not_begun)?
            .read_table(table, Some(bytes))
            .map_err(|error| Problem::load(&error))
    }
}

#[wasm_bindgen]
#[derive(Debug, Default)]
pub struct CompareSession {
    snapshots: [Option<SnapshotBuilder>; 2],
    diff: Option<DiffBuilder>,
    bundle: Option<BundleIntake>,
    comparison: Option<Comparison>,
    attachments: [Option<Attachment>; 2],
}

#[wasm_bindgen]
impl CompareSession {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn diff_files() -> Vec<String> {
        std::iter::once("manifest.json")
            .chain(DiffTable::ALL.map(DiffTable::file_name))
            .map(str::to_owned)
            .collect()
    }

    pub fn begin_bundle(&mut self, bytes: &[u8]) -> Result<(), JsValue> {
        let descriptor = ComparisonDescriptor::read(bytes)
            .map_err(|error| archive_problem(error.to_string()))?;
        self.begin_reported(Some(descriptor)).map_err(Into::into)
    }

    pub fn begin_pair(&mut self) -> Result<(), JsValue> {
        self.begin_reported(None).map_err(Into::into)
    }

    pub fn finish_pair(&mut self) -> Result<(), JsValue> {
        let pair = self.bundle.take().ok_or_else(not_begun)?;
        if pair.descriptor.is_some() {
            return Err(invalid_request("a comparison bundle requires its included diff").into());
        }
        let snapshots = pair.checked_snapshots()?;
        self.comparison = Some(Comparison {
            snapshots,
            diff: None,
        });
        Ok(())
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives a side and JavaScript byte arrays"
    )]
    pub fn finish_bundle_side(
        &mut self,
        side: Ts<CompareSide>,
        descriptor: Option<Vec<u8>>,
        report: Option<Vec<u8>>,
        policy: Option<Vec<u8>>,
    ) -> Result<(), JsValue> {
        let index = side.to_rust().map_err(invalid_request)?.index();
        let bundle = self.bundle.as_mut().ok_or_else(not_begun)?;
        let (snapshot, identity) = bundle.builders[index]
            .take()
            .ok_or_else(not_begun)?
            .finish_with_identity(PolicyAttachment {
                descriptor: descriptor.as_deref(),
                report: report.as_deref(),
                policy: policy.as_deref(),
            })
            .map_err(|error| Problem::load(&error))?;
        if let Some(descriptor) = &bundle.descriptor
            && identity != descriptor.snapshot_id(BundleSide::ALL[index])
        {
            return Err(archive_problem(format!(
                "{} snapshot-id does not match comparison.json",
                BundleSide::ALL[index].name(),
            ))
            .into());
        }
        if bundle.descriptor.is_some()
            && let PolicyAvailability::Unavailable(reason) = snapshot.policy_availability()
        {
            return Err(archive_problem(format!(
                "{} structure attachment: {reason:?}",
                BundleSide::ALL[index].name()
            ))
            .into());
        }
        bundle.checked[index] = Some(Box::new(snapshot));
        Ok(())
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives a JavaScript value"
    )]
    pub fn read(
        &mut self,
        role: Ts<CompareBundle>,
        file: &str,
        bytes: &[u8],
    ) -> Result<(), JsValue> {
        let role = role.to_rust().map_err(invalid_request)?;
        let limits = Limits::default();
        if self.comparison.is_some() {
            return Err(Problem::new("comparison", M::InvalidRequest).into());
        }
        let manifest = file == "manifest.json";
        if let CompareBundle::Diff = role {
            if let Some(bundle) = &mut self.bundle {
                if bundle.descriptor.is_none() {
                    return Err(invalid_request("the snapshot pair does not carry a diff").into());
                }
                bundle.diff_identity.read(file, bytes).map_err(|expected| {
                    archive_problem(format!("expected comparison diff member {expected}"))
                })?;
            }
            if manifest && self.diff.is_none() {
                self.diff =
                    Some(DiffBuilder::begin(bytes, limits).map_err(|error| Problem::load(&error))?);
            } else {
                let table = DiffTable::ALL
                    .into_iter()
                    .find(|table| table.file_name() == file)
                    .ok_or_else(unknown_table)?;
                self.diff
                    .as_mut()
                    .ok_or_else(not_begun)?
                    .read_table(table, bytes)
                    .map_err(|error| Problem::load(&error))?;
            }
        } else {
            let side = usize::from(matches!(role, CompareBundle::New));
            if let Some(bundle) = &mut self.bundle {
                return bundle.read(side, file, bytes).map_err(Into::into);
            }
            if manifest && self.snapshots[side].is_none() {
                self.snapshots[side] = Some(
                    SnapshotBuilder::begin(bytes, limits).map_err(|error| Problem::load(&error))?,
                );
            } else {
                let table = Table::ALL
                    .into_iter()
                    .find(|table| table.file_name() == file)
                    .ok_or_else(unknown_table)?;
                self.snapshots[side]
                    .as_mut()
                    .ok_or_else(not_begun)?
                    .read_table(table, bytes)
                    .map_err(|error| Problem::load(&error))?;
            }
        }
        Ok(())
    }

    pub fn finish(&mut self, profile: Option<Ts<CompareProfile>>) -> Result<(), JsValue> {
        let options = profile
            .map(|profile| profile.to_rust())
            .transpose()
            .map_err(invalid_request)?
            .unwrap_or_default()
            .into();
        let diff = self.diff.take().ok_or_else(not_begun)?;
        let snapshots = if let Some(bundle) = self.bundle.take() {
            let descriptor = bundle
                .descriptor
                .as_ref()
                .ok_or_else(|| invalid_request("the snapshot pair does not carry a diff"))?;
            if !bundle.diff_identity.matches(descriptor.diff_id()) {
                return Err(archive_problem("diff-id does not match comparison.json").into());
            }
            let [old, new] = bundle.checked;
            let composite = [&old, &new]
                .into_iter()
                .flatten()
                .any(|side| side.snapshot().manifest().is_composite());
            descriptor
                .check_graphs(composite, diff.schema())
                .map_err(|error| archive_problem(error.to_string()))?;
            [
                ComparisonSnapshot::Reported(old.ok_or_else(not_begun)?),
                ComparisonSnapshot::Reported(new.ok_or_else(not_begun)?),
            ]
        } else {
            let [old, new] = std::mem::take(&mut self.snapshots);
            let finish = |builder: Option<SnapshotBuilder>| {
                builder
                    .ok_or_else(not_begun)?
                    .finish()
                    .map(|snapshot| ComparisonSnapshot::Plain(Box::new(snapshot)))
                    .map_err(|error| Problem::load(&error))
            };
            [finish(old)?, finish(new)?]
        };
        let diff = diff
            .finish(snapshots[0].model(), snapshots[1].model(), &options)
            .map_err(|error| Problem::load(&error))?;
        self.comparison = Some(Comparison {
            snapshots,
            diff: Some(diff),
        });
        Ok(())
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives a JavaScript value"
    )]
    pub fn query(&self, request: Ts<CompareRequest>) -> Result<Ts<CompareView>, JsValue> {
        let request = request.to_rust().map_err(invalid_request)?;
        compare_view::view(self.diff_model()?, request)
            .map_err(invalid_request)?
            .into_ts()
            .map_err(|error| {
                Problem::new("binding", M::BindingFailed)
                    .with_diagnostic(error.to_string())
                    .into()
            })
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives the JavaScript value"
    )]
    pub fn paired_map(&self, request: Ts<PairedMapRequest>) -> Result<Ts<PairedMapReply>, JsValue> {
        let request = request.to_rust().map_err(invalid_request)?;
        let comparison = self.comparison()?;
        compare_map_view::project(&comparison.snapshots, &request)
            .map_err(invalid_request)?
            .into_ts()
            .map_err(|error| {
                Problem::new("binding", M::BindingFailed)
                    .with_diagnostic(error.to_string())
                    .into()
            })
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives the JavaScript value"
    )]
    pub fn paired_direction_evidence(
        &self,
        request: Ts<PairedDirectionEvidenceRequest>,
    ) -> Result<Ts<PairedDirectionEvidence>, JsValue> {
        let request = request.to_rust().map_err(invalid_request)?;
        compare_map_view::direction_evidence(&self.comparison()?.snapshots, &request)
            .map_err(invalid_request)?
            .into_ts()
            .map_err(|error| {
                Problem::new("binding", M::BindingFailed)
                    .with_diagnostic(error.to_string())
                    .into()
            })
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives the JavaScript side value"
    )]
    pub fn bundled_sources(
        &self,
        side: Ts<CompareSide>,
        descriptor: &[u8],
    ) -> Result<Ts<Originals>, JsValue> {
        let sources = self
            .snapshot(side.to_rust().map_err(invalid_request)?)?
            .bundled_sources(descriptor)
            .map_err(|error| archive_problem(error.to_string()))?;
        Originals {
            files: sources
                .into_iter()
                .map(|(name, size)| Original {
                    name,
                    size: u32::try_from(size).expect("admitted source size"),
                })
                .collect(),
        }
        .into_ts()
        .map_err(|error| archive_problem(error.to_string()).into())
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives the JavaScript side value"
    )]
    pub fn bundled_source(
        &self,
        side: Ts<CompareSide>,
        path: &str,
    ) -> Result<Option<Ts<Original>>, JsValue> {
        self.snapshot(side.to_rust().map_err(invalid_request)?)?
            .bundled_source(path)
            .map(|(name, size)| Original { name, size }.into_ts())
            .transpose()
            .map_err(|error| archive_problem(error.to_string()).into())
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives JavaScript values"
    )]
    pub fn verify_source(
        &self,
        side: Ts<CompareSide>,
        path: String,
        bytes: Vec<u8>,
        request: Ts<SourceRequest>,
    ) -> Result<Ts<SourceEvidence>, JsValue> {
        let model = self.snapshot(side.to_rust().map_err(invalid_request)?)?;
        let request = request.to_rust().map_err(invalid_request)?;
        let verified = source::verify(model, path, bytes)?;
        Attachment(verified)
            .evidence(model, &request)?
            .into_ts()
            .map_err(|error| {
                Problem::new("binding", M::BindingFailed)
                    .with_diagnostic(error.to_string())
                    .into()
            })
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives JavaScript values"
    )]
    pub fn snapshot_query(
        &self,
        side: Ts<CompareSide>,
        request: Ts<Request>,
    ) -> Result<Ts<View>, JsValue> {
        let side = side.to_rust().map_err(invalid_request)?;
        let request = request.to_rust().map_err(invalid_request)?;
        crate::query::view(self.snapshot(side)?, &request)?
            .into_ts()
            .map_err(binding_error)
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives JavaScript values"
    )]
    pub fn snapshot_tree(&self, request: Ts<Request>) -> Result<Ts<View>, JsValue> {
        let request = request.to_rust().map_err(invalid_request)?;
        let snapshots = &self.comparison()?.snapshots;
        crate::compare_tree::query([snapshots[0].model(), snapshots[1].model()], request)?
            .into_ts()
            .map_err(binding_error)
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives JavaScript values"
    )]
    pub fn snapshot_map(
        &self,
        side: Ts<CompareSide>,
        request: Ts<MapRequest>,
    ) -> Result<Ts<MapReply>, JsValue> {
        let side = side.to_rust().map_err(invalid_request)?;
        let request = request.to_rust().map_err(invalid_request)?;
        let snapshot = &self.comparison()?.snapshots[side.index()];
        map_view::project(snapshot.model(), snapshot.report(), &request)
            .map_err(invalid_request)?
            .into_ts()
            .map_err(binding_error)
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives JavaScript values"
    )]
    pub fn snapshot_summary(
        &self,
        request: Ts<SummaryRequest>,
    ) -> Result<Ts<SummaryReply>, JsValue> {
        let request = request.to_rust().map_err(invalid_request)?;
        let [old, current] = &self.comparison()?.snapshots;
        summary_view::project(
            current.model(),
            current.report(),
            Some((old.model(), old.report())),
            &request,
        )
        .map_err(invalid_request)?
        .into_ts()
        .map_err(binding_error)
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives JavaScript values"
    )]
    pub fn attach_side_source(
        &mut self,
        side: Ts<CompareSide>,
        path: String,
        bytes: Vec<u8>,
        request: Ts<SourceRequest>,
    ) -> Result<Ts<SourceEvidence>, JsValue> {
        let side = side.to_rust().map_err(invalid_request)?;
        self.attachments[side.index()] = None;
        let model = self.snapshot(side)?;
        let request = request.to_rust().map_err(invalid_request)?;
        let attached = Attachment(source::verify(model, path, bytes)?);
        let evidence = attached
            .evidence(model, &request)?
            .into_ts()
            .map_err(binding_error)?;
        self.attachments[side.index()] = Some(attached);
        Ok(evidence)
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives JavaScript values"
    )]
    pub fn side_source(
        &self,
        side: Ts<CompareSide>,
        request: Ts<SourceRequest>,
    ) -> Result<Ts<SourceEvidence>, JsValue> {
        let side = side.to_rust().map_err(invalid_request)?;
        let request = request.to_rust().map_err(invalid_request)?;
        self.attachment(side)?
            .evidence(self.snapshot(side)?, &request)?
            .into_ts()
            .map_err(binding_error)
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives JavaScript values"
    )]
    pub fn side_source_markers(
        &self,
        side: Ts<CompareSide>,
        hide_tests: bool,
    ) -> Result<Ts<SourceMarkers>, JsValue> {
        let side = side.to_rust().map_err(invalid_request)?;
        self.attachment(side)?
            .markers(self.snapshot(side)?, hide_tests)?
            .into_ts()
            .map_err(binding_error)
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives JavaScript values"
    )]
    pub fn side_source_lines(
        &self,
        side: Ts<CompareSide>,
        path: String,
        bytes: Vec<u8>,
        lines: &[u32],
    ) -> Result<Vec<String>, JsValue> {
        let side = side.to_rust().map_err(invalid_request)?;
        let model = self.snapshot(side)?;
        let source = source::verify(model, path, bytes)?;
        let preview = source::lines(model, &source, lines)?;
        Ok(preview
            .snippets
            .into_iter()
            .map(Option::unwrap_or_default)
            .collect())
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives JavaScript values"
    )]
    pub fn detach_side_source(&mut self, side: Ts<CompareSide>) -> Result<(), JsValue> {
        let side = side.to_rust().map_err(invalid_request)?;
        self.attachments[side.index()] = None;
        Ok(())
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives a JavaScript value"
    )]
    pub fn has_file(&self, side: Ts<CompareSide>, path: &str) -> Result<bool, JsValue> {
        let model = self.snapshot(side.to_rust().map_err(invalid_request)?)?;
        Ok(model.file_row(path).is_some())
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives a JavaScript value"
    )]
    pub fn source_candidates(
        &self,
        side: Ts<CompareSide>,
        entity: &str,
    ) -> Result<Ts<CompareLocations>, JsValue> {
        let model = self.snapshot(side.to_rust().map_err(invalid_request)?)?;
        let value = CompareLocations {
            items: model
                .source_candidates(entity)
                .into_iter()
                .flatten()
                .map(|candidate| CompareLocation {
                    path: candidate.file.to_owned(),
                    range: candidate.name.0,
                    body: candidate.body.map(|range| range.0),
                })
                .collect(),
        };
        value.into_ts().map_err(|error| {
            Problem::new("binding", M::BindingFailed)
                .with_diagnostic(error.to_string())
                .into()
        })
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives JavaScript values"
    )]
    pub fn verify_evidence_anchor(
        &self,
        side: Ts<CompareSide>,
        entity: &str,
        value: Option<Ts<CompareAnchor>>,
        scope: Option<Ts<CompareAnchorScope>>,
    ) -> Result<bool, JsValue> {
        let model = self.snapshot(side.to_rust().map_err(invalid_request)?)?;
        let anchor = value
            .map(|anchor| anchor.to_rust())
            .transpose()
            .map_err(invalid_request)?;
        let scope = scope
            .map(|scope| scope.to_rust())
            .transpose()
            .map_err(invalid_request)?;
        if model.entity(entity).detail.is_none() {
            return Ok(false);
        }
        let Some(anchor) = anchor else {
            return Ok(scope.is_none());
        };
        let Some(file) = model.file_row(&anchor.path) else {
            return Ok(false);
        };
        let Some(lookup) = model.entity(&anchor.definition_key).detail else {
            return Ok(false);
        };
        let EntityRow {
            def: Some(definition),
            member_of,
            ..
        } = lookup.row
        else {
            return Ok(false);
        };
        Ok(
            (entity == anchor.definition_key || member_of.as_deref() == Some(entity))
                && definition.file == anchor.path
                && definition.name.0 == anchor.name
                && definition.body.map(|body| body.0) == anchor.body
                && file.bytes == anchor.file_bytes
                && file.sha256.eq_ignore_ascii_case(&anchor.file_sha256)
                && scope.is_none_or(|scope| scope.matches(&anchor, file)),
        )
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives a JavaScript value"
    )]
    pub fn verify_reference_site(&self, value: Ts<CompareEvidenceSite>) -> Result<bool, JsValue> {
        let site = value.to_rust().map_err(invalid_request)?;
        let model = self.snapshot(site.side)?;
        Ok(model.has_reference_site(
            &site.from,
            &site.to,
            &site.roles,
            &site.path,
            Range(site.range),
        ))
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives a JavaScript value"
    )]
    pub fn reference_site_count(&self, side: Ts<CompareSide>) -> Result<usize, JsValue> {
        let side = side.to_rust().map_err(invalid_request)?;
        Ok(self.diff_model()?.reference_site_count(side.into()))
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the wasm-bindgen ABI receives a JavaScript value"
    )]
    pub fn reference_site_ordinal(
        &self,
        value: Ts<CompareEvidenceSite>,
    ) -> Result<Option<usize>, JsValue> {
        let site = value.to_rust().map_err(invalid_request)?;
        let comparison = self.comparison()?;
        Ok(self.diff_model()?.reference_site_ordinal(
            site.side.into(),
            comparison.snapshots[site.side.index()].model(),
            (&site.from, &site.to),
            &site.roles,
            &site.path,
            Range(site.range),
        ))
    }
}

impl CompareSession {
    fn begin_reported(&mut self, descriptor: Option<ComparisonDescriptor>) -> Result<(), Problem> {
        if self.bundle.is_some()
            || self.diff.is_some()
            || self.comparison.is_some()
            || self.snapshots.iter().any(Option::is_some)
        {
            return Err(invalid_request("comparison intake has already begun"));
        }
        self.bundle = Some(BundleIntake {
            descriptor,
            diff_identity: ComparisonDiffIdentity::default(),
            builders: [None, None],
            checked: [None, None],
        });
        Ok(())
    }

    fn diff_model(&self) -> Result<&DiffModel, Problem> {
        self.comparison()?
            .diff
            .as_ref()
            .ok_or_else(|| invalid_request("the snapshot pair does not carry a diff"))
    }

    fn attachment(&self, side: CompareSide) -> Result<&Attachment, Problem> {
        self.attachments[side.index()]
            .as_ref()
            .ok_or_else(|| Problem::new("source", M::AttachSource))
    }

    fn snapshot(&self, side: CompareSide) -> Result<&SnapshotModel, Problem> {
        Ok(self.comparison()?.snapshots[side.index()].model())
    }

    fn comparison(&self) -> Result<&Comparison, Problem> {
        self.comparison
            .as_ref()
            .ok_or_else(|| Problem::new("comparison", M::SnapshotRequired))
    }
}

fn not_begun() -> Problem {
    Problem::new("comparison", M::BeginSnapshot)
}
fn unknown_table() -> Problem {
    Problem::new("table-order", M::UnknownTable)
}
fn invalid_request(error: impl std::fmt::Display) -> Problem {
    Problem::new("request", M::InvalidRequest).with_diagnostic(error.to_string())
}

fn binding_error(error: impl std::fmt::Display) -> JsValue {
    Problem::new("binding", M::BindingFailed)
        .with_diagnostic(error.to_string())
        .into()
}
