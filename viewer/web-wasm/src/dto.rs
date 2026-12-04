use gosanja_schema::position::Range;
use gosanja_viewer_model::{Coverage, CoverageIssue, CoverageStatus, LoadError, LoadErrorKind};
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::JsValue;

#[derive(Debug, Tsify, Serialize)]
pub struct Admission {
    pub files: Vec<&'static str>,
    pub snapshot_bytes: usize,
    pub table_bytes: usize,
    pub record_bytes: usize,
    pub records: u32,
    pub source_bytes: usize,
}

#[derive(Debug, Tsify, Serialize)]
pub struct Problem {
    pub kind: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<Box<LimitHit>>,
}

impl Problem {
    pub(crate) fn new(kind: &str, message: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            message: message.into(),
            file: None,
            line: None,
            limit: None,
        }
    }

    pub(crate) fn limit(file: &str, name: &str, maximum: u64, observed: u64) -> Self {
        let mut problem = Self::new("limit", "Input exceeds the snapshot viewer limit.");
        problem.file = Some(file.into());
        problem.limit = Some(Box::new(LimitHit {
            name: name.into(),
            maximum: maximum.to_string(),
            observed: observed.to_string(),
            excess: observed.saturating_sub(maximum).to_string(),
            at_least: false,
        }));
        problem
    }

    pub(crate) fn load(error: &LoadError) -> Self {
        let kind = match error.kind {
            LoadErrorKind::Version => "version",
            LoadErrorKind::TableOrder => "table-order",
            LoadErrorKind::MissingTable => "missing-table",
            LoadErrorKind::Limit => "limit",
            LoadErrorKind::Malformed => "malformed",
            LoadErrorKind::Count => "count",
            LoadErrorKind::Duplicate => "duplicate",
            LoadErrorKind::Dangling => "dangling",
            LoadErrorKind::Cycle => "cycle",
        };
        let mut problem = Self::new(kind, &error.detail);
        problem.file = Some(error.file.into());
        problem.line = error.line;
        problem
    }
}

impl From<Problem> for JsValue {
    fn from(problem: Problem) -> Self {
        problem
            .into_ts()
            .map_or_else(|error| JsValue::from_str(&error.to_string()), Into::into)
    }
}

#[derive(Debug, Tsify, Serialize)]
pub struct LimitHit {
    pub name: String,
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
    pub title: String,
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
}

impl View {
    pub(crate) fn new(title: impl Into<String>) -> Self {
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
        }
    }

    pub(crate) fn fact(&mut self, label: &str, value: impl Into<String>) {
        self.facts.push(Fact {
            label: label.into(),
            value: value.into(),
        });
    }
}

#[derive(Clone, Debug, Serialize, Tsify)]
pub struct RelationshipLabel {
    pub source: String,
    pub target: String,
    pub source_file: String,
    pub target_file: String,
}

#[derive(Clone, Debug, Serialize, Tsify)]
pub struct Row {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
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
    pub detail: Option<String>,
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
    pub(crate) fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            badge: None,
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

    pub(crate) fn link(label: impl Into<String>, route: Route) -> Self {
        let mut row = Self::new(label);
        row.route = Some(route);
        row
    }

    pub(crate) fn with_target(mut self, key: &str) -> Self {
        self.target = Some(key.into());
        self
    }

    pub(crate) fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub(crate) fn with_provenance(mut self, source: impl Into<String>) -> Self {
        self.provenance.push(source.into());
        self
    }

    pub(crate) fn with_badge(mut self, badge: impl Into<String>) -> Self {
        self.badge = Some(badge.into());
        self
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
    pub label: String,
    pub value: String,
}

#[derive(Debug, Serialize, Tsify)]
pub struct CoverageInfo {
    pub status: Status,
    pub layers: Vec<Fact>,
    pub issues: usize,
    pub notes: Vec<String>,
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
                label: format!("{} · {}", entry.scope, word(entry.layer)),
                value: word(entry.state),
            })
            .collect();
        let issues = coverage.issues.len();
        let notes = coverage
            .issues
            .iter()
            .take(8)
            .map(|issue| match issue {
                CoverageIssue::Gap { row, scope } => format!(
                    "{} · {}",
                    word(row.gap),
                    row.file.as_deref().or(*scope).unwrap_or("scope uncertain")
                ),
                CoverageIssue::Advisory(row) => format!("Advisory · {}", word(row.gap)),
                CoverageIssue::TestEvidenceUnavailable {
                    scope,
                    layer,
                    state,
                } => format!(
                    "{scope} · test classification: {} {}",
                    word(layer),
                    word(state)
                ),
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
