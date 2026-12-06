use gosanja_schema::snapshot::RefRole;
use gosanja_viewer_model::structure::summary::{
    ComparisonIssue, DependencyGrouping, MapChange, MapFilter, MapGrouping, MapItem,
    MapObservation, MapQuery, PairedMap, PairedMapCounts, PolicyAvailability, ReferenceFilter,
    Summary, SummaryError, SummaryOptions, SummaryView,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

use crate::compare_session::ComparisonSnapshot;
use crate::compare_view::CompareSide;
use crate::map_view::{
    self, MapCard, MapDependencyGroupKey, MapDirectionKey, MapEvidenceGrouping, MapKey,
    MapParentScope, MapReply,
};

#[derive(Debug, Deserialize, Tsify)]
pub struct PairedMapRequest {
    scope: MapParentScope,
    #[serde(default)]
    policy_rule: Option<String>,
    #[serde(default)]
    hide_tests: bool,
    #[serde(default)]
    #[tsify(
        type = "Array<'import' | 'write' | 'read' | 'render' | 'generated' | 'test' | 'forward-definition' | 'unknown'>"
    )]
    roles: Vec<RefRole>,
    #[serde(default)]
    minimum_references: usize,
    #[serde(default)]
    expanded: Vec<MapKey>,
    #[serde(default)]
    changes: Vec<PairedChange>,
}

#[derive(Debug, Deserialize, Tsify)]
pub struct PairedDirectionEvidenceRequest {
    map: PairedMapRequest,
    side: CompareSide,
    direction: MapDirectionKey,
    grouping: MapEvidenceGrouping,
    group: Option<MapDependencyGroupKey>,
    #[serde(default)]
    offset: usize,
}

#[derive(Debug, Serialize, Tsify)]
pub struct PairedDirectionEvidence {
    evidence: Observation<MapReply>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct PairedMapReply {
    items: Vec<PairCard>,
    directions: Vec<PairDirection>,
    item_counts: PairedCounts,
    direction_counts: PairedCounts,
    cycle_files: [Option<usize>; 2],
    item_issues: Vec<PairedIssue>,
    direction_issues: Vec<PairedIssue>,
    test_files: [bool; 2],
    hidden_test_files: usize,
    hidden_test_directions: usize,
    hidden_role_directions: usize,
    hidden_minimum_directions: usize,
    hidden_change_items: usize,
    hidden_change_directions: usize,
    hidden_directions: usize,
    eligible_directions: usize,
    maximum_references: usize,
}

#[derive(Debug, Serialize, Tsify)]
struct PairedCounts {
    previous: Option<usize>,
    current: Option<usize>,
    added: Option<usize>,
    removed: Option<usize>,
}

impl From<PairedMapCounts> for PairedCounts {
    fn from(counts: PairedMapCounts) -> Self {
        Self {
            previous: counts.previous,
            current: counts.current,
            added: counts.added,
            removed: counts.removed,
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
enum PairedIssue {
    SnapshotSchema,
    Tool,
    Scope,
    CaptureScope {
        path: String,
    },
    Adapter {
        path: String,
    },
    Indexer {
        path: String,
    },
    Layer {
        path: String,
        layer: String,
        previous: String,
        current: String,
    },
    ReferenceBasis,
    Policy,
}

impl From<ComparisonIssue<'_>> for PairedIssue {
    fn from(issue: ComparisonIssue<'_>) -> Self {
        match issue {
            ComparisonIssue::SnapshotSchema => Self::SnapshotSchema,
            ComparisonIssue::Tool => Self::Tool,
            ComparisonIssue::Selection => Self::Scope,
            ComparisonIssue::CaptureScope { path } => Self::CaptureScope { path: path.into() },
            ComparisonIssue::Adapter { path } => Self::Adapter { path: path.into() },
            ComparisonIssue::Indexer { path } => Self::Indexer { path: path.into() },
            ComparisonIssue::Layer {
                path,
                layer,
                previous,
                current,
            } => Self::Layer {
                path: path.into(),
                layer: format!("{layer:?}"),
                previous: format!("{previous:?}"),
                current: format!("{current:?}"),
            },
            ComparisonIssue::ReferenceBasis => Self::ReferenceBasis,
            ComparisonIssue::PolicyModules
            | ComparisonIssue::PolicyRule
            | ComparisonIssue::PolicyCoverage => Self::Policy,
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, Tsify)]
#[serde(rename_all = "kebab-case")]
enum PairedChange {
    Added,
    Removed,
    Changed,
    Retained,
}

impl From<MapChange> for PairedChange {
    fn from(change: MapChange) -> Self {
        match change {
            MapChange::Added => Self::Added,
            MapChange::Removed => Self::Removed,
            MapChange::Changed => Self::Changed,
            MapChange::Retained => Self::Retained,
        }
    }
}

impl From<PairedChange> for MapChange {
    fn from(change: PairedChange) -> Self {
        match change {
            PairedChange::Added => Self::Added,
            PairedChange::Removed => Self::Removed,
            PairedChange::Changed => Self::Changed,
            PairedChange::Retained => Self::Retained,
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
#[serde(tag = "kind", content = "value", rename_all = "kebab-case")]
enum Observation<T> {
    Value(T),
    Absent,
    Unavailable,
}

impl<T> Observation<T> {
    fn from_map<U>(value: MapObservation<U>, project: impl FnOnce(U) -> T) -> Self {
        match value {
            MapObservation::Value(value) => Self::Value(project(value)),
            MapObservation::Absent => Self::Absent,
            MapObservation::Unavailable => Self::Unavailable,
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
struct PairCard {
    key: MapKey,
    previous: Observation<MapCard>,
    current: Observation<MapCard>,
    change: Option<PairedChange>,
}

#[derive(Debug, Serialize, Tsify)]
struct PairDirection {
    key: MapDirectionKey,
    previous: Observation<usize>,
    current: Observation<usize>,
    change: Option<PairedChange>,
}

fn card(item: MapItem<'_>) -> MapCard {
    MapCard {
        definition: None,
        key: item.id.into(),
        parent: item.parent.map(Into::into),
        expanded: item.expanded,
        counts: item.counts.into(),
    }
}

fn summary<'a>(
    snapshot: &'a ComparisonSnapshot,
    request: &PairedMapRequest,
) -> Result<Summary<'a>, SummaryError> {
    if let ComparisonSnapshot::Reported(report) = snapshot
        && report.policy_availability() == PolicyAvailability::Verified
    {
        let rule = match &request.scope {
            MapParentScope::PolicyModule { rule, .. } => Some(rule.as_str()),
            _ => request
                .policy_rule
                .as_deref()
                .or_else(|| report.policy_rule_names().next()),
        };
        if let Some(rule) = rule {
            return report.summary(rule);
        }
    }
    snapshot.model().summary(SummaryOptions::default())
}

fn with_map<T>(
    snapshots: &[ComparisonSnapshot; 2],
    request: &PairedMapRequest,
    visit: impl FnOnce(PairedMap<'_>, [&SummaryView<'_, '_>; 2]) -> Result<T, SummaryError>,
) -> Result<T, SummaryError> {
    let previous = summary(&snapshots[0], request)?;
    let current = summary(&snapshots[1], request)?;
    let filter = if request.hide_tests {
        ReferenceFilter::ExcludeTests
    } else {
        ReferenceFilter::All
    };
    let previous = previous.comparison_view(request.scope.native(), filter)?;
    let current = current.comparison_view(request.scope.native(), filter)?;
    let expanded: Vec<_> = request.expanded.iter().filter_map(MapKey::native).collect();
    let changes: Vec<_> = request
        .changes
        .iter()
        .copied()
        .map(MapChange::from)
        .collect();
    let pair = previous.compare_map_changes(
        &current,
        MapQuery {
            grouping: if matches!(request.scope, MapParentScope::Snapshot) {
                MapGrouping::PolicyModules
            } else {
                MapGrouping::Children
            },
            expanded: &expanded,
            filter: MapFilter {
                roles: &request.roles,
                minimum_references: request.minimum_references,
            },
        },
        &changes,
    );
    visit(pair, [&previous, &current])
}

pub(crate) fn direction_evidence(
    snapshots: &[ComparisonSnapshot; 2],
    request: &PairedDirectionEvidenceRequest,
) -> Result<PairedDirectionEvidence, SummaryError> {
    with_map(snapshots, &request.map, |pair, _| {
        let from = request
            .direction
            .from
            .native()
            .ok_or(SummaryError::UnknownScope)?;
        let to = request
            .direction
            .to
            .native()
            .ok_or(SummaryError::UnknownScope)?;
        let row = pair
            .directions
            .into_iter()
            .find(|edge| edge.from == from && edge.to == to)
            .ok_or(SummaryError::UnknownScope)?;
        let selected = [row.previous, row.current];
        let grouping = DependencyGrouping::from(request.grouping);
        let evidence = match &selected[request.side.index()] {
            MapObservation::Value(direction) => Observation::Value(map_view::paged_dependencies(
                snapshots[request.side.index()].model(),
                &direction.grouped(grouping),
                request.group.as_ref(),
                request.offset,
            )?),
            MapObservation::Absent => Observation::Absent,
            MapObservation::Unavailable => Observation::Unavailable,
        };
        Ok(PairedDirectionEvidence { evidence })
    })
}

pub(crate) fn project(
    snapshots: &[ComparisonSnapshot; 2],
    request: &PairedMapRequest,
) -> Result<PairedMapReply, SummaryError> {
    with_map(snapshots, request, |pair, views| {
        let hidden_directions = pair.hidden.tests.dependencies
            + pair.hidden.roles.dependencies
            + pair.hidden.minimum_references.dependencies
            + pair.hidden_change_directions;
        let eligible_directions = pair.directions.len() + hidden_directions;
        Ok(PairedMapReply {
            items: pair
                .items
                .into_iter()
                .map(|item| PairCard {
                    key: item.id.into(),
                    previous: Observation::from_map(item.previous, card),
                    current: Observation::from_map(item.current, card),
                    change: item.change.map(Into::into),
                })
                .collect(),
            directions: pair
                .directions
                .into_iter()
                .map(|edge| PairDirection {
                    key: MapDirectionKey {
                        from: edge.from.into(),
                        to: edge.to.into(),
                    },
                    previous: Observation::from_map(edge.previous, |value| value.references()),
                    current: Observation::from_map(edge.current, |value| value.references()),
                    change: edge.change.map(Into::into),
                })
                .collect(),
            item_counts: pair.item_counts.into(),
            direction_counts: pair.direction_counts.into(),
            cycle_files: std::array::from_fn(|side| {
                (!request.hide_tests || pair.test_files[side])
                    .then(|| views[side].cycle_counts().files_in_cycles)
            }),
            item_issues: pair.item_issues.into_iter().map(Into::into).collect(),
            direction_issues: pair.direction_issues.into_iter().map(Into::into).collect(),
            test_files: pair.test_files,
            hidden_test_files: pair.hidden.tests.files,
            hidden_test_directions: pair.hidden.tests.dependencies,
            hidden_role_directions: pair.hidden.roles.dependencies,
            hidden_minimum_directions: pair.hidden.minimum_references.dependencies,
            hidden_change_items: pair.hidden_change_items,
            hidden_change_directions: pair.hidden_change_directions,
            hidden_directions,
            eligible_directions,
            maximum_references: pair.maximum_references,
        })
    })
}
