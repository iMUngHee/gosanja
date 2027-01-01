use gosanja_schema::position::Range;
use gosanja_schema::snapshot::{Context, GapKind, GapRow, Manifest, Scope};
use gosanja_viewer_model::structure::summary::{
    GapKindCount, PolicyCountBasis, PolicyGrouping, PolicyReferenceSite, PolicyRelation,
    PolicyTargetPlacement,
};
use gosanja_viewer_model::{
    Coverage, CoverageIssue, CoverageStatus, LoadError, LoadErrorKind, PositionError, QueryError,
    SourceError,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::JsValue;

fn build_label(context: &Context) -> String {
    if context.features.is_empty() {
        context.target.clone()
    } else {
        format!("{} [{}]", context.target, context.features.join(", "))
    }
}

fn scoped(scope: &Scope, label: String, multiple: bool) -> String {
    if multiple {
        format!("{} · {label}", scope.identity())
    } else {
        label
    }
}

pub(crate) fn builds(manifest: &Manifest) -> Vec<String> {
    manifest
        .scopes
        .iter()
        .filter_map(|scope| {
            Some(scoped(
                scope,
                build_label(scope.context.as_ref()?),
                manifest.is_composite(),
            ))
        })
        .collect()
}

// A composite can reorder its scopes. Missing context cannot establish a change.
pub(crate) fn build_changes(previous: &Manifest, current: &Manifest) -> Vec<String> {
    fn key(scope: &Scope) -> (&str, Option<&str>) {
        let adapter = scope.adapter.as_ref().map(|a| a.name.as_str());
        (
            scope.identity(),
            if scope.id.is_some() { None } else { adapter },
        )
    }
    if previous.is_composite() != current.is_composite() {
        return vec![];
    }
    let before: std::collections::BTreeMap<_, _> = previous
        .scopes
        .iter()
        .filter_map(|scope| Some((key(scope), scope.context.as_ref()?)))
        .collect();
    current
        .scopes
        .iter()
        .filter_map(|scope| {
            let old = *before.get(&key(scope))?;
            let new = scope.context.as_ref()?;
            (old != new).then(|| {
                scoped(
                    scope,
                    format!("{} → {}", build_label(old), build_label(new)),
                    current.is_composite(),
                )
            })
        })
        .collect()
}

#[derive(Debug, Tsify, Serialize)]
pub struct Admission {
    pub files: Vec<&'static str>,
    pub report_graph_files: Vec<&'static str>,
    pub structure_files: Vec<&'static str>,
    pub structure_policy_bytes: u32,
    pub structure_report_bytes: u32,
    pub snapshot_bytes: usize,
    pub table_bytes: usize,
    pub record_bytes: usize,
    pub records: u32,
    pub source_bytes: usize,
    pub bundle_bytes: u32,
    pub bundle_end_bytes: u32,
    pub source_descriptor_bytes: u32,
}

#[derive(Debug, Serialize, Tsify)]
pub struct ReportCountBasis {
    relations: Vec<String>,
    reference_site: &'static str,
    target_placement: &'static str,
    group_by: &'static str,
    exclude_tests: bool,
    test_entity_and_ancestors: bool,
}

impl From<PolicyCountBasis<'_>> for ReportCountBasis {
    fn from(basis: PolicyCountBasis<'_>) -> Self {
        Self {
            relations: basis
                .relations
                .iter()
                .map(|relation| {
                    match relation {
                        PolicyRelation::Ref => "ref",
                        PolicyRelation::Implements => "implements",
                    }
                    .into()
                })
                .collect(),
            reference_site: match basis.reference_site {
                PolicyReferenceSite::First => "first",
                PolicyReferenceSite::All => "all",
            },
            target_placement: match basis.target_placement {
                PolicyTargetPlacement::UniqueGroup => "unique-group",
                PolicyTargetPlacement::DirectDefinition => "direct-definition",
            },
            group_by: match basis.group_by {
                PolicyGrouping::File => "file",
                PolicyGrouping::Module => "module",
                PolicyGrouping::WorkspacePackage => "workspace-package",
            },
            exclude_tests: basis.exclude_tests,
            test_entity_and_ancestors: basis.test_entity_and_ancestors,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Tsify)]
#[serde(untagged)]
pub enum DisplayText {
    Recorded(String),
    Message(Box<DisplayMessage>),
}

impl DisplayText {
    pub(crate) fn recorded(value: impl Into<String>) -> Self {
        Self::Recorded(value.into())
    }
}

impl From<DisplayMessage> for DisplayText {
    fn from(value: DisplayMessage) -> Self {
        Self::Message(Box::new(value))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Tsify)]
#[serde(tag = "id", rename_all = "camelCase")]
pub enum DisplayMessage {
    Attributes,
    BrowseTargets,
    CallLine,
    CallObservation,
    CallPoint,
    CallRange,
    CollisionMembers,
    ContainedEntities,
    Declaration,
    Declarations,
    DefinitionBody,
    DefinitionName,
    Directives,
    DroppedLocalReferences,
    Entities,
    Entity,
    ExternalPackages,
    ExternalSymbols,
    ExternalSymbol,
    File,
    FileGaps,
    FileNotRecorded,
    Files,
    Gap,
    Gaps,
    HiddenDefinitions,
    HiddenFiles,
    HiddenGaps,
    HiddenRelationships,
    IncomingRelationships,
    IndexedFiles,
    Key,
    Kind,
    Language,
    ListIndexedFiles,
    NoBodyRange,
    NoOutline,
    NoRecordedDefinition,
    OutgoingRelationships,
    Outline,
    OutsideScopes,
    ParentFolder,
    ParentOutline,
    Producer,
    Provenance,
    Qualifiers,
    RecordedDefinitions,
    RecordedFiles,
    RecordedGaps,
    RecordedLines,
    RecordedRange,
    Reference,
    RelatedGaps,
    RelationshipSites,
    Relationships,
    Scope,
    Search,
    Sites,
    SnapshotSchema,
    Symbol,
    SyntaxImport,
    SyntaxOutline,
    SyntaxProvenance,
    SyntaxRows,
    Targets,
    TestClassification,
    Visibility,
    Number {
        decimal: String,
    },
    DirectorySummary {
        files: usize,
        definitions: usize,
        gaps: usize,
    },
    FileSummary {
        language: Option<String>,
        definitions: usize,
        gaps: usize,
    },
    GapOnly {
        gaps: usize,
    },
    ExternalSummary {
        manager: String,
        version: String,
        symbols: usize,
    },
    LayerSummary {
        base: String,
        syntax: String,
        calls: String,
        build: String,
    },
    ScopeLayer {
        scope: String,
        layer: String,
    },
    LayerState {
        state: String,
    },
    GapNote {
        code: String,
        path: Option<String>,
    },
    Advisory {
        code: String,
    },
    TestEvidenceUnavailable {
        scope: String,
        layer: String,
        state: String,
    },
    RelationKinds {
        kinds: Vec<String>,
    },
    GapTitle {
        code: String,
    },
    BindingFailed,
    InvalidRequest,
    ViewerLimit,
    UnsupportedSnapshot,
    TableOrder,
    UnknownTable,
    MissingTable,
    MalformedInput,
    CountMismatch,
    DuplicateRecord,
    DanglingRecord,
    ContainmentCycle,
    BeginSnapshot,
    SnapshotRequired,
    AttachSource,
    MissingSourceFile,
    MissingSourceDigest,
    SourceSizeMismatch,
    SourceDigestMismatch,
    SourceInvalidUtf8,
    SourceLimit,
    PositionLine,
    PositionColumn,
    PositionOffset,
    PositionReversed,
    PositionLimit,
    PositionOtherFile,
    InvalidQueryLimit,
    UnknownEntity,
    UnknownScope,
    UnknownTarget,
    UnknownRelation,
    UnknownOutlinePath,
}

impl DisplayMessage {
    pub(crate) fn number(value: &impl ToString) -> Self {
        Self::Number {
            decimal: value.to_string(),
        }
    }
}

#[derive(Debug, Tsify, Serialize)]
pub struct Problem {
    pub kind: String,
    pub message: Box<DisplayMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostic: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<Box<LimitHit>>,
}

impl Problem {
    pub(crate) fn new(kind: &str, message: DisplayMessage) -> Self {
        Self {
            kind: kind.into(),
            message: Box::new(message),
            diagnostic: None,
            file: None,
            line: None,
            limit: None,
        }
    }

    pub(crate) fn limit(file: &str, name: LimitName, maximum: u64, observed: u64) -> Self {
        let mut problem = Self::new("limit", DisplayMessage::ViewerLimit);
        problem.file = Some(file.into());
        problem.limit = Some(Box::new(LimitHit {
            name,
            maximum: maximum.to_string(),
            observed: observed.to_string(),
            excess: observed.saturating_sub(maximum).to_string(),
            at_least: false,
        }));
        problem
    }

    pub(crate) fn with_diagnostic(mut self, diagnostic: impl Into<String>) -> Self {
        self.diagnostic = Some(diagnostic.into());
        self
    }

    pub(crate) fn load(error: &LoadError) -> Self {
        use DisplayMessage as M;
        let (kind, message) = match error.kind {
            LoadErrorKind::Version => ("version", M::UnsupportedSnapshot),
            LoadErrorKind::TableOrder => ("table-order", M::TableOrder),
            LoadErrorKind::MissingTable => ("missing-table", M::MissingTable),
            LoadErrorKind::Limit => ("limit", M::ViewerLimit),
            LoadErrorKind::Malformed => ("malformed", M::MalformedInput),
            LoadErrorKind::Count => ("count", M::CountMismatch),
            LoadErrorKind::Duplicate => ("duplicate", M::DuplicateRecord),
            LoadErrorKind::Dangling => ("dangling", M::DanglingRecord),
            LoadErrorKind::Cycle => ("cycle", M::ContainmentCycle),
        };
        let mut problem = Self::new(kind, message).with_diagnostic(&error.detail);
        problem.file = Some(error.file.into());
        problem.line = error.line;
        problem
    }
}

impl From<SourceError> for Problem {
    fn from(error: SourceError) -> Self {
        use DisplayMessage as M;
        let message = match error {
            SourceError::MissingFile => M::MissingSourceFile,
            SourceError::MissingDigest => M::MissingSourceDigest,
            SourceError::SizeMismatch => M::SourceSizeMismatch,
            SourceError::DigestMismatch => M::SourceDigestMismatch,
            SourceError::InvalidUtf8 => M::SourceInvalidUtf8,
            SourceError::Limit => M::SourceLimit,
        };
        Self::new("source", message)
    }
}

impl From<PositionError> for Problem {
    fn from(error: PositionError) -> Self {
        use DisplayMessage as M;
        let message = match error {
            PositionError::Line => M::PositionLine,
            PositionError::Column => M::PositionColumn,
            PositionError::Offset => M::PositionOffset,
            PositionError::Reversed => M::PositionReversed,
            PositionError::Limit => M::PositionLimit,
        };
        Self::new("position", message)
    }
}

impl From<QueryError> for Problem {
    fn from(error: QueryError) -> Self {
        use DisplayMessage as M;
        let message = match error {
            QueryError::InvalidLimit => M::InvalidQueryLimit,
            QueryError::UnknownEntity => M::UnknownEntity,
            QueryError::UnknownScope => M::UnknownScope,
            QueryError::UnknownTarget => M::UnknownTarget,
            QueryError::UnknownRelation => M::UnknownRelation,
            QueryError::UnknownOutlinePath => M::UnknownOutlinePath,
        };
        Self::new("query", message)
    }
}

impl From<Problem> for JsValue {
    fn from(problem: Problem) -> Self {
        problem
            .into_ts()
            .map_or_else(|error| JsValue::from_str(&error.to_string()), Into::into)
    }
}

#[derive(Debug, PartialEq, Eq, Tsify, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LimitName {
    ManifestBytes,
    SnapshotBytes,
    SnapshotRecords,
    TableBytes,
    RecordBytes,
    SourceBytes,
}

#[derive(Debug, Tsify, Serialize)]
pub struct LimitHit {
    pub name: LimitName,
    pub maximum: String,
    pub observed: String,
    pub excess: String,
    pub at_least: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Route {
    Overview,
    Entities {
        parent: Option<String>,
    },
    Entity {
        key: String,
    },
    Search {
        text: String,
    },
    Files {
        directory: String,
    },
    FlatFiles,
    File {
        path: String,
    },
    Targets,
    Externals,
    External {
        package: PackageId,
    },
    Gaps {
        file: Option<String>,
        entity: Option<String>,
    },
    Relationships {
        key: String,
        incoming: bool,
    },
    RelatedSites {
        key: String,
        incoming: bool,
    },
    Sites {
        id: usize,
    },
    Outline {
        key: String,
        path: Vec<usize>,
    },
    Declarations {
        key: String,
    },
    Collision {
        key: String,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize, Tsify)]
pub struct PackageId {
    pub manager: String,
    pub name: String,
    pub version: String,
}

#[derive(Debug, Deserialize, Tsify)]
pub struct Request {
    pub route: Route,
    pub offset: usize,
    pub target: Option<String>,
    pub hide_tests: bool,
}

#[derive(Debug, Serialize, Tsify)]
pub struct View {
    pub title: DisplayText,
    pub rows: Vec<Row>,
    pub scopes: Vec<Row>,
    pub links: Vec<Row>,
    pub facts: Vec<Fact>,
    pub breadcrumb: Vec<Row>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coverage: Option<CoverageInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub excluded: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unplaced_gaps: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap_kinds: Option<Vec<GapKindSummary>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub representative_file: Option<String>,
}

impl View {
    pub(crate) fn new(title: impl Into<DisplayText>) -> Self {
        Self {
            title: title.into(),
            rows: Vec::new(),
            scopes: Vec::new(),
            links: Vec::new(),
            facts: Vec::new(),
            breadcrumb: Vec::new(),
            coverage: None,
            next: None,
            previous: None,
            total: None,
            excluded: None,
            target_label: None,
            unplaced_gaps: None,
            gap_kinds: None,
            representative_file: None,
        }
    }

    pub(crate) fn fact(&mut self, label: DisplayMessage, value: impl Into<DisplayText>) {
        self.facts.push(Fact {
            label,
            value: value.into(),
        });
    }
}

#[derive(Clone, Debug, Serialize, Tsify)]
pub struct RelationshipLabel {
    pub source: String,
    pub target: String,
    pub source_file: DisplayText,
    pub target_file: DisplayText,
}

#[derive(Clone, Debug, Serialize, Tsify)]
pub struct Row {
    pub label: DisplayText,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub badge: Option<DisplayText>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap_info: Option<GapInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap_display: Option<crate::source::VisualAnchor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_gaps: Option<Vec<ScopeGap>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recorded_language: Option<String>,
    pub provenance: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap_count: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relationship: Option<RelationshipLabel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<DisplayText>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<Route>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

impl Row {
    pub(crate) fn new(label: impl Into<DisplayText>) -> Self {
        Self {
            label: label.into(),
            badge: None,
            gap_kind: None,
            gap_info: None,
            gap_display: None,
            scope_gaps: None,
            recorded_language: None,
            provenance: Vec::new(),
            offset: None,
            count: None,
            gap_count: None,
            relationship: None,
            detail: None,
            container: None,
            route: None,
            location: None,
            target: None,
        }
    }

    pub(crate) fn link(label: impl Into<DisplayText>, route: Route) -> Self {
        let mut row = Self::new(label);
        row.route = Some(route);
        row
    }

    pub(crate) fn with_target(mut self, key: &str) -> Self {
        self.target = Some(key.into());
        self
    }

    pub(crate) fn with_detail(mut self, detail: impl Into<DisplayText>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub(crate) fn with_provenance(mut self, source: impl Into<String>) -> Self {
        self.provenance.push(source.into());
        self
    }

    pub(crate) fn with_badge(mut self, badge: impl Into<DisplayText>) -> Self {
        self.badge = Some(badge.into());
        self
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct GapKindSummary {
    #[tsify(type = "string")]
    pub kind: GapKind,
    pub rows: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub codes: Vec<String>,
}

impl From<GapKindCount> for GapKindSummary {
    fn from(value: GapKindCount) -> Self {
        Self {
            kind: value.kind,
            rows: value.rows,
            codes: value.codes,
        }
    }
}

#[derive(Clone, Debug, Serialize, Tsify)]
pub struct GapInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[tsify(type = "{ file: string; line: number; col?: number; name?: string }")]
    pub anchor: Option<gosanja_schema::contract::Anchor>,
}

impl From<&GapRow> for GapInfo {
    fn from(gap: &GapRow) -> Self {
        Self {
            code: gap.code.clone(),
            scope: gap.scope.clone(),
            layer: gap.layer.map(word),
            detail: gap.detail.map(word),
            anchor: if gap.gap == GapKind::Unanchored {
                gap.anchor.clone()
            } else {
                None
            },
        }
    }
}

/// A file or module and the number of files that depend on it.
#[derive(Debug, Serialize, Tsify)]
pub struct SummaryRank {
    item: String,
    files: usize,
}

impl From<gosanja_viewer_model::structure::summary::FanIn<'_>> for SummaryRank {
    fn from(row: gosanja_viewer_model::structure::summary::FanIn<'_>) -> Self {
        Self {
            item: row.item.into(),
            files: row.depending_files,
        }
    }
}

#[derive(Clone, Debug, Serialize, Tsify)]
pub struct ScopeGap {
    path: String,
    adapter: String,
    reason: String,
}

impl From<gosanja_viewer_model::UnavailableScope<'_>> for ScopeGap {
    fn from(row: gosanja_viewer_model::UnavailableScope<'_>) -> Self {
        Self {
            path: row.path.to_owned(),
            adapter: row.adapter.to_owned(),
            reason: row.reason.to_owned(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize, Tsify)]
pub struct Location {
    pub file: String,
    pub line: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<LocationKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<[u32; 2]>,
}

impl Location {
    pub(crate) fn gap(gap: &GapRow) -> Option<Self> {
        if let Some((file, range)) = gap.file.as_deref().zip(gap.range) {
            return Some(Self::range(file, range).with_kind(LocationKind::Gap));
        }
        if gap.gap != GapKind::UnresolvedRoot {
            return None;
        }
        gap.anchor.as_ref().map(|anchor| Self {
            file: anchor.file.clone(),
            line: anchor.line,
            kind: Some(LocationKind::Gap),
            column: anchor.col,
            end: None,
        })
    }

    pub(crate) fn range(file: &str, range: Range) -> Self {
        let [line, column, end_line, end_column] = range.0;
        Self {
            file: file.into(),
            line,
            kind: None,
            column: Some(column),
            end: Some([end_line, end_column]),
        }
    }

    pub(crate) fn with_kind(mut self, kind: LocationKind) -> Self {
        self.kind = Some(kind);
        self
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum LocationKind {
    Definition,
    Reference,
    Gap,
}

#[derive(Debug, Serialize, Tsify)]
pub struct Fact {
    pub label: DisplayMessage,
    pub value: DisplayText,
}

#[derive(Debug, Serialize, Tsify)]
pub struct CoverageInfo {
    pub status: Status,
    pub layers: Vec<Fact>,
    pub issues: usize,
    pub notes: Vec<DisplayMessage>,
}

#[derive(Debug, Serialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Recorded,
    Partial,
    Unavailable,
}

impl From<Coverage<'_>> for CoverageInfo {
    fn from(coverage: Coverage<'_>) -> Self {
        let status = match coverage.status {
            CoverageStatus::Recorded => Status::Recorded,
            CoverageStatus::Partial => Status::Partial,
            CoverageStatus::Unavailable => Status::Unavailable,
        };
        let layers = coverage
            .layers
            .into_iter()
            .map(|entry| Fact {
                label: DisplayMessage::ScopeLayer {
                    scope: entry.scope.into(),
                    layer: word(entry.layer),
                },
                value: DisplayMessage::LayerState {
                    state: word(entry.state),
                }
                .into(),
            })
            .collect();
        let issues = coverage.issues.len();
        let notes = coverage
            .issues
            .iter()
            .take(8)
            .map(|issue| match issue {
                CoverageIssue::Gap { row, scope } => DisplayMessage::GapNote {
                    code: word(row.gap),
                    path: row.file.as_deref().or(*scope).map(str::to_owned),
                },
                CoverageIssue::Advisory(row) => DisplayMessage::Advisory {
                    code: word(row.gap),
                },
                CoverageIssue::TestEvidenceUnavailable {
                    scope,
                    layer,
                    state,
                } => DisplayMessage::TestEvidenceUnavailable {
                    scope: (*scope).into(),
                    layer: word(layer),
                    state: word(state),
                },
            })
            .collect();
        Self {
            status,
            layers,
            issues,
            notes,
        }
    }
}

pub(crate) fn word(value: impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(value)) => value,
        _ => "unknown".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::{Manifest, build_changes, builds};

    #[test]
    fn build_changes_require_two_recorded_contexts_and_match_composite_ids() {
        let mut previous: Manifest = serde_json::from_str(include_str!(
            "../../../fixtures/diff-basic/old/expected/manifest.json"
        ))
        .unwrap();
        let mut current = previous.clone();
        assert_eq!(build_changes(&previous, &current), Vec::<String>::new());
        current.scopes[0].context = None;
        assert_eq!(builds(&current), Vec::<String>::new());
        assert_eq!(build_changes(&previous, &current), Vec::<String>::new());
        previous.schema = gosanja_schema::snapshot::COMPOSITE_SCHEMA_VERSION.to_string();
        previous.scopes[0].id = Some("api".into());
        let mut extra = previous.scopes[0].clone();
        extra.id = Some("worker".into());
        extra.context.as_mut().unwrap().target = "linux/arm64".into();
        previous.scopes.push(extra);
        current = previous.clone();
        current.scopes.reverse();
        assert_eq!(build_changes(&previous, &current), Vec::<String>::new());
        current.scopes[0]
            .context
            .as_mut()
            .unwrap()
            .features
            .push("extra".into());
        assert_eq!(builds(&current)[0], "worker · linux/arm64 [extra]");
        assert_eq!(
            build_changes(&previous, &current),
            ["worker · linux/arm64 → linux/arm64 [extra]"]
        );
    }
}
