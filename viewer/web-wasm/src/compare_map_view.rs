use std::cmp::Reverse;
use std::collections::BTreeMap;

use gosanja_schema::snapshot::{GapKind, LayerState, RefRole};
use gosanja_viewer_model::structure::summary::{
    ComparisonIssue, DependencyGrouping, GapKindCount, MapChange, MapFilter, MapGrouping, MapItem,
    MapObservation, MapQuery, PairedMap, PairedMapCounts, PolicyAvailability, ReferenceBasis,
    ReferenceFilter, Summary, SummaryError, SummaryOptions, SummaryView,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

use crate::compare_session::ComparisonSnapshot;
use crate::compare_view::CompareSide;
use crate::dto::GapKindSummary;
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
    summary_test_basis: bool,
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
    #[serde(default)]
    summary_directions: Vec<MapDirectionKey>,
}

#[derive(Debug, Deserialize, Tsify)]
pub struct PairedDirectionEvidenceRequest {
    map: PairedMapRequest,
    side: CompareSide,
    direction: MapDirectionKey,
    grouping: MapEvidenceGrouping,
    group: Option<MapDependencyGroupKey>,
    #[serde(default)]
    summary_directory: bool,
    #[serde(default)]
    offset: usize,
}

#[derive(Debug, Serialize, Tsify)]
pub struct PairedDirectionEvidence {
    evidence: Observation<MapReply>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct PairedMapReply {
    #[serde(skip_serializing_if = "Option::is_none")]
    first_changed_file: Option<ChangedFile>,
    items: Vec<PairCard>,
    directions: Vec<PairDirection>,
    summary_directions: Vec<SummaryMapDirection>,
    item_counts: PairedCounts,
    direction_counts: PairedCounts,
    cycle_files: [Option<usize>; 2],
    cycle_excluded_kinds: Vec<&'static str>,
    item_issues: Vec<PairedIssue>,
    direction_issues: Vec<PairedIssue>,
    cycle_issues: Vec<PairedIssue>,
    gap_kinds: Vec<PairedGapKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scope_gaps: Option<[Vec<crate::dto::ScopeGap>; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    omitted_paths: Option<Vec<String>>,
    cycle_test_basis: [CycleTestBasis; 2],
    test_files: [bool; 2],
    build_changes: Vec<String>,
    tools_match: bool,
    layers_match: bool,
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
struct ChangedFile {
    path: String,
    previous: bool,
    current: bool,
}

#[derive(Debug, Serialize, Tsify)]
struct PairedGapKind {
    #[tsify(type = "string")]
    kind: GapKind,
    observations: [Option<GapKindSummary>; 2],
}

fn paired_gap_kinds(views: [Vec<GapKindCount>; 2]) -> Vec<PairedGapKind> {
    let mut kinds: BTreeMap<GapKind, [Option<GapKindSummary>; 2]> = BTreeMap::new();
    for (side, rows) in views.into_iter().enumerate() {
        for row in rows {
            let observations = kinds.entry(row.kind).or_default();
            observations[side] = Some(row.into());
        }
    }
    let mut rows: Vec<_> = kinds
        .into_iter()
        .map(|(kind, observations)| PairedGapKind { kind, observations })
        .collect();
    rows.sort_unstable_by_key(|row| {
        let total = row
            .observations
            .iter()
            .flatten()
            .map(|gap| gap.rows)
            .sum::<usize>();
        (Reverse(total), row.kind)
    });
    rows
}

#[test]
fn paired_gap_kinds_order_the_union_and_keep_absent_sides_empty() {
    let count = |kind, rows| GapKindCount {
        kind,
        rows,
        codes: Vec::new(),
    };
    let kinds = paired_gap_kinds([
        vec![
            count(GapKind::SymbolCollision, 2),
            count(GapKind::OpaqueRegion, 4),
        ],
        vec![
            count(GapKind::SkippedFile, 2),
            count(GapKind::OpaqueRegion, 1),
        ],
    ]);
    assert_eq!(
        kinds.iter().map(|row| row.kind).collect::<Vec<_>>(),
        [
            GapKind::OpaqueRegion,
            GapKind::SymbolCollision,
            GapKind::SkippedFile
        ],
    );
    let rows = |index: usize| {
        kinds[index]
            .observations
            .each_ref()
            .map(|gap| gap.as_ref().map(|gap| gap.rows))
    };
    assert_eq!(rows(0), [Some(4), Some(1)]);
    assert_eq!(rows(1), [Some(2), None]);
    assert_eq!(rows(2), [None, Some(2)]);
}

#[derive(Debug, Serialize, Tsify)]
struct PairedCounts {
    previous: Option<usize>,
    current: Option<usize>,
    added: Option<usize>,
    removed: Option<usize>,
    changed: Option<usize>,
    sites_moved: Option<usize>,
}

impl From<PairedMapCounts> for PairedCounts {
    fn from(counts: PairedMapCounts) -> Self {
        Self {
            previous: counts.previous,
            current: counts.current,
            added: counts.added,
            removed: counts.removed,
            changed: counts.changed,
            sites_moved: counts.sites_moved,
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
#[serde(rename_all = "kebab-case")]
enum CycleTestBasis {
    IncludesTests,
    ExcludesTests,
    Unavailable,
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
        #[tsify(type = "'present' | 'absent' | 'failed' | 'not-requested' | 'unknown'")]
        previous: LayerState,
        #[tsify(type = "'present' | 'absent' | 'failed' | 'not-requested' | 'unknown'")]
        current: LayerState,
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
            ComparisonIssue::CaptureScope { path, .. } => Self::CaptureScope { path: path.into() },
            ComparisonIssue::Adapter { path, .. } => Self::Adapter { path: path.into() },
            ComparisonIssue::Indexer { path, .. } => Self::Indexer { path: path.into() },
            ComparisonIssue::Layer {
                path,
                layer,
                previous,
                current,
                ..
            } => Self::Layer {
                path: path.into(),
                layer: format!("{layer:?}"),
                previous,
                current,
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
    SitesMoved,
    Retained,
}

impl From<MapChange> for PairedChange {
    fn from(change: MapChange) -> Self {
        match change {
            MapChange::Added => Self::Added,
            MapChange::Removed => Self::Removed,
            MapChange::Changed => Self::Changed,
            MapChange::SitesMoved => Self::SitesMoved,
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
            PairedChange::SitesMoved => Self::SitesMoved,
            PairedChange::Retained => Self::Retained,
        }
    }
}

#[derive(Debug, PartialEq, Serialize, Tsify)]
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

#[derive(Debug, Serialize, Tsify)]
struct SummaryMapDirection {
    direction: PairDirection,
    map_line: bool,
}

fn named_directories(key: &MapDirectionKey) -> Option<(&str, &str)> {
    match (&key.from, &key.to) {
        (MapKey::Directory { path: from }, MapKey::Directory { path: to }) => Some((from, to)),
        _ => None,
    }
}

fn card(item: MapItem<'_>) -> MapCard {
    item.into()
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
    visit: impl FnOnce(
        PairedMap<'_>,
        [&SummaryView<'_, '_>; 2],
        MapQuery<'_>,
        &[MapChange],
    ) -> Result<T, SummaryError>,
) -> Result<T, SummaryError> {
    let previous = summary(&snapshots[0], request)?;
    let current = summary(&snapshots[1], request)?;
    let filter = |summary: &Summary<'_>| {
        if request.hide_tests && (!request.summary_test_basis || summary.test_files_available()) {
            ReferenceFilter::ExcludeTests
        } else {
            ReferenceFilter::All
        }
    };
    let previous = previous.comparison_view(request.scope.native(), filter(&previous))?;
    let current = current.comparison_view(request.scope.native(), filter(&current))?;
    let expanded: Vec<_> = request.expanded.iter().filter_map(MapKey::native).collect();
    let changes: Vec<_> = request
        .changes
        .iter()
        .copied()
        .map(MapChange::from)
        .collect();
    let query = MapQuery {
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
    };
    let pair = previous.compare_map_changes(&current, query, &changes);
    visit(pair, [&previous, &current], query, &changes)
}

pub(crate) fn direction_evidence(
    snapshots: &[ComparisonSnapshot; 2],
    request: &PairedDirectionEvidenceRequest,
) -> Result<PairedDirectionEvidence, SummaryError> {
    with_map(snapshots, &request.map, |pair, views, _, _| {
        let side = request.side.index();
        let grouping = DependencyGrouping::from(request.grouping);
        if request.summary_directory {
            let (from, to) =
                named_directories(&request.direction).ok_or(SummaryError::UnknownScope)?;
            let observed =
                views[side].named_directory_dependency(from, to, grouping, &request.map.roles);
            let evidence = if request.map.hide_tests
                && !request.map.summary_test_basis
                && !pair.test_files[side]
            {
                Observation::Unavailable
            } else if observed.references > 0 {
                Observation::Value(map_view::paged_dependencies(
                    snapshots[side].model(),
                    None,
                    &observed,
                    request.group.as_ref(),
                    request.offset,
                )?)
            } else if pair.direction_issues.is_empty() {
                Observation::Absent
            } else {
                Observation::Unavailable
            };
            return Ok(PairedDirectionEvidence { evidence });
        }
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
        let evidence = match &selected[request.side.index()] {
            MapObservation::Value(direction) => Observation::Value(map_view::paged_dependencies(
                snapshots[request.side.index()].model(),
                None,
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

#[expect(
    clippy::too_many_lines,
    reason = "projects paired observations and their comparison basis together"
)]
pub(crate) fn project(
    snapshots: &[ComparisonSnapshot; 2],
    request: &PairedMapRequest,
) -> Result<PairedMapReply, SummaryError> {
    let previous = snapshots[0].model().manifest();
    let current = snapshots[1].model().manifest();
    let same_scopes = previous.scopes.len() == current.scopes.len()
        && previous
            .scopes
            .iter()
            .zip(&current.scopes)
            .all(|(old, new)| old.path == new.path);
    let tools_match = previous.tool == current.tool
        && same_scopes
        && previous
            .scopes
            .iter()
            .zip(&current.scopes)
            .all(|(old, new)| old.adapter == new.adapter && old.indexers == new.indexers);
    let layers_match = same_scopes
        && previous
            .scopes
            .iter()
            .zip(&current.scopes)
            .all(|(old, new)| old.layers == new.layers);
    with_map(snapshots, request, |pair, views, query, changes| {
        let restricted = views[0].shared_capture(views[1]);
        let omitted_paths = restricted.as_ref().map(|(_, omitted)| {
            omitted
                .iter()
                .map(|scope| scope.path)
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .map(str::to_owned)
                .collect()
        });
        let figure_views = match &restricted {
            Some((restricted, _)) => restricted.each_ref(),
            None => views,
        };
        let directions_comparable = pair.direction_issues.is_empty();
        let format = |figures: &PairedMap<'_>| {
            let counts = [figures.item_counts.into(), figures.direction_counts.into()];
            let issues = [
                &figures.item_issues,
                &figures.direction_issues,
                &figures.cycle_issues,
            ]
            .map(|row| row.iter().cloned().map(PairedIssue::from).collect());
            (counts, issues)
        };
        let ([item_counts, direction_counts], [item_issues, direction_issues, cycle_issues]) =
            if restricted.is_some() {
                let [old, new] = figure_views;
                format(&old.compare_map_changes(new, query, changes))
            } else {
                format(&pair)
            };
        let hidden_directions = pair.hidden.tests.dependencies
            + pair.hidden.roles.dependencies
            + pair.hidden.minimum_references.dependencies
            + pair.hidden_change_directions;
        let eligible_directions = pair.directions.len() + hidden_directions;
        let directions: Vec<_> = pair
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
            .collect();
        let summary_directions = summary_map_directions(
            request,
            views,
            pair.test_files,
            directions_comparable,
            &directions,
        );
        let cycle_files = std::array::from_fn(|side| {
            (!request.hide_tests || request.summary_test_basis || pair.test_files[side])
                .then(|| figure_views[side].cycle_counts().files_in_cycles)
        });
        let scope_gaps: [Vec<_>; 2] = std::array::from_fn(|side| {
            snapshots[side]
                .model()
                .unavailable_scopes()
                .into_iter()
                .filter(|gap| match &request.scope {
                    MapParentScope::Directory { path } => {
                        gap.path == path
                            || gosanja_schema::snapshot::scope_contains_file(gap.path, path)
                            || gosanja_schema::snapshot::scope_contains_file(path, gap.path)
                    }
                    _ => true,
                })
                .map(crate::dto::ScopeGap::from)
                .collect()
        });
        Ok(PairedMapReply {
            first_changed_file: pair
                .items
                .iter()
                .filter_map(|item| item.first_changed_file)
                .min()
                .map(|path| ChangedFile {
                    path: path.to_owned(),
                    previous: snapshots[0].model().file_row(path).is_some(),
                    current: snapshots[1].model().file_row(path).is_some(),
                }),
            gap_kinds: paired_gap_kinds(views.map(SummaryView::gap_kinds)),
            omitted_paths,
            scope_gaps: scope_gaps
                .iter()
                .any(|side| !side.is_empty())
                .then_some(scope_gaps),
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
            directions,
            summary_directions,
            item_counts,
            direction_counts,
            cycle_files,
            cycle_excluded_kinds: figure_views
                .iter()
                .map(|view| view.cycle_excluded_kinds())
                .find(|kinds| !kinds.is_empty())
                .unwrap_or_default()
                .to_vec(),
            item_issues,
            direction_issues,
            cycle_issues,
            cycle_test_basis: std::array::from_fn(|side| {
                if cycle_files[side].is_none() {
                    CycleTestBasis::Unavailable
                } else if views[side].basis() == ReferenceBasis::All {
                    CycleTestBasis::IncludesTests
                } else {
                    CycleTestBasis::ExcludesTests
                }
            }),
            test_files: pair.test_files,
            build_changes: crate::dto::build_changes(previous, current),
            tools_match,
            layers_match,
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

fn summary_map_directions(
    request: &PairedMapRequest,
    views: [&SummaryView<'_, '_>; 2],
    test_files: [bool; 2],
    comparable: bool,
    drawn: &[PairDirection],
) -> Vec<SummaryMapDirection> {
    let keys = || {
        request
            .summary_directions
            .iter()
            .filter_map(named_directories)
    };
    let counts = views.map(|view| view.named_directory_counts(keys(), &request.roles));
    request
        .summary_directions
        .iter()
        .filter_map(|key| {
            let endpoints = named_directories(key)?;
            let observe = |side: usize| {
                if request.hide_tests && !request.summary_test_basis && !test_files[side] {
                    return Observation::Unavailable;
                }
                match counts[side][&endpoints] {
                    0 if comparable => Observation::Absent,
                    0 => Observation::Unavailable,
                    count => Observation::Value(count),
                }
            };
            let previous = observe(0);
            let current = observe(1);
            // The exact directory sites are a subset of the map line's sites.
            let map_line = drawn.iter().find(|edge| {
                edge.key.from == key.from
                    && edge.key.to == key.to
                    && edge.previous == previous
                    && edge.current == current
            });
            let change = match (map_line, &previous, &current) {
                (Some(edge), _, _) => edge.change,
                (_, Observation::Absent, Observation::Value(_)) => Some(PairedChange::Added),
                (_, Observation::Value(_), Observation::Absent) => Some(PairedChange::Removed),
                _ => None,
            };
            Some(SummaryMapDirection {
                direction: PairDirection {
                    key: key.clone(),
                    previous,
                    current,
                    change,
                },
                map_line: map_line.is_some(),
            })
        })
        .collect()
}
