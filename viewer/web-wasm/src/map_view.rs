mod definitions;
mod parts;

use std::collections::{BTreeMap, BTreeSet};

use gosanja_schema::snapshot::{GapKind, RefRole};
use gosanja_viewer_model::structure::summary::{
    Cycle, Dependencies, DependencyGrouping, DependencyItem, DependencySelection, EvidenceScope,
    FilteredDependency, ItemCounts, MapFilter, MapGrouping, MapItemId, MapQuery, ObservationKind,
    PermissionScope, PolicyAvailability, PolicyRule, ReferenceFilter, ReportedSnapshot, Scope,
    Summary, SummaryError, SummaryOptions, SummaryView,
};
use gosanja_viewer_model::{Direction, PageRequest, SnapshotModel, diff::TestView};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

use crate::dto::{Location, LocationKind, ReportCountBasis, SummaryRank};
use crate::structure_view::{self, StructureRole, StructureScope};

const SHOWN_DEPENDED_FILES: usize = 5;

#[derive(Debug, Clone, Deserialize, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum MapParentScope {
    Snapshot,
    Directory { path: String },
    PolicyModule { rule: String, name: String },
}

impl MapParentScope {
    pub(crate) fn native(&self) -> Scope<'_> {
        match self {
            Self::Snapshot => Scope::Snapshot,
            Self::Directory { path } => Scope::Directory(path),
            Self::PolicyModule { name, .. } => Scope::PolicyModule(name),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Tsify)]
#[serde(untagged)]
pub enum MapScope {
    File(FileScope),
    Cycle(CycleScope),
    Parent(MapParentScope),
}

#[derive(Debug, Clone, Deserialize, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum CycleScope {
    Cycle { id: String, parent: MapParentScope },
}

#[derive(Debug, Clone, Deserialize, Serialize, Tsify)]
#[serde(untagged)]
pub enum FileMapParent {
    Cycle(CycleScope),
    Parent(MapParentScope),
}

#[derive(Debug, Clone, Deserialize, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum FileScope {
    File {
        path: String,
        parent: FileMapParent,
        view: FileMapView,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum FileMapView {
    Whole,
    Focused { anchor: String },
}

type FileQuery<'a> = (&'a str, &'a FileMapView);

impl MapScope {
    fn parts(&self) -> (&MapParentScope, Option<&str>, Option<FileQuery<'_>>) {
        match self {
            Self::Cycle(CycleScope::Cycle { id, parent }) => (parent, Some(id), None),
            Self::Parent(parent) => (parent, None, None),
            Self::File(FileScope::File { path, parent, view }) => {
                let (parent, cycle) = match parent {
                    FileMapParent::Cycle(CycleScope::Cycle { id, parent }) => {
                        (parent, Some(id.as_str()))
                    }
                    FileMapParent::Parent(parent) => (parent, None),
                };
                (parent, cycle, Some((path, view)))
            }
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Ord, PartialOrd, Deserialize, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum MapKey {
    Definition { token: String },
    File { path: String },
    Directory { path: String },
    PolicyModule { name: String },
    ModuleDirectory { module: String, path: String },
}

impl MapKey {
    pub(crate) fn native(&self) -> Option<MapItemId<'_>> {
        Some(match self {
            Self::Definition { .. } => return None,
            Self::File { path } => MapItemId::File(path),
            Self::Directory { path } => MapItemId::Directory(path),
            Self::PolicyModule { name } => MapItemId::PolicyModule(name),
            Self::ModuleDirectory { module, path } => MapItemId::ModuleDirectory { module, path },
        })
    }
}

impl From<MapItemId<'_>> for MapKey {
    fn from(id: MapItemId<'_>) -> Self {
        match id {
            MapItemId::File(path) => Self::File { path: path.into() },
            MapItemId::Directory(path) => Self::Directory { path: path.into() },
            MapItemId::PolicyModule(name) => Self::PolicyModule { name: name.into() },
            MapItemId::ModuleDirectory { module, path } => Self::ModuleDirectory {
                module: module.into(),
                path: path.into(),
            },
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Tsify)]
pub struct MapDirectionKey {
    pub from: MapKey,
    pub to: MapKey,
}

#[derive(Debug, Clone, Deserialize, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum MapSelectionKey {
    Scope,
    Boundary {
        scope: MapParentScope,
    },
    File {
        path: String,
    },
    Definition {
        key: String,
    },
    DefinitionGroup {
        key: String,
    },
    Direction {
        direction: MapDirectionKey,
    },
    PolicyDirection {
        rule: String,
        from: String,
        to: String,
    },
}

#[derive(Debug, Clone, Eq, PartialEq, Ord, PartialOrd, Deserialize, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum MapDependencyGroupKey {
    File { path: Option<String> },
    Definition { key: String },
    UnplacedTarget { key: String },
}

impl From<DependencyItem<'_>> for MapDependencyGroupKey {
    fn from(item: DependencyItem<'_>) -> Self {
        match item {
            DependencyItem::DependingFile(path) => Self::File {
                path: path.map(str::to_owned),
            },
            DependencyItem::ReferencedDefinition(key) => Self::Definition { key: key.into() },
            DependencyItem::UnplacedTarget(key) => Self::UnplacedTarget { key: key.into() },
        }
    }
}

#[derive(Debug, Deserialize, Tsify)]
pub struct MapRequest {
    pub scope: MapScope,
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
    /// When absent, the map opens the containers that hold everything by themselves.
    #[serde(default)]
    expanded: Option<Vec<MapKey>>,
    #[serde(default)]
    collapsed_definitions: Option<Vec<String>>,
    #[serde(default)]
    collapsed_peer_files: Option<Vec<String>>,
    pub action: MapAction,
}

#[derive(Debug, Deserialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum MapAction {
    Scene,
    Cycles {
        offset: usize,
    },
    Gaps {
        offset: usize,
        #[tsify(type = "string")]
        gap_kind: Option<GapKind>,
    },
    GapEvidence {
        offset: usize,
        group: MapGapKey,
    },
    FileDefinitions {
        path: String,
        offset: usize,
    },
    Outline {
        keys: Vec<String>,
    },
    Neighborhood {
        item: MapKey,
        incoming: bool,
    },
    Neighborhoods {
        item: MapKey,
    },
    RestoreLegacy {
        bookmark: MapLegacySelection,
    },
    Dependencies(MapDependencyRequest),
    /// The modules and folders a file, folder or module exchanges references with.
    Parts {
        selection: MapSelectionKey,
    },
    DefinitionIdentity {
        path: String,
        key: String,
    },
}

impl MapAction {
    /// Whether the answer depends on which cards are expanded.
    fn draws_cards(&self) -> bool {
        match self {
            Self::Scene
            | Self::Neighborhood { .. }
            | Self::Neighborhoods { .. }
            | Self::RestoreLegacy { .. } => true,
            Self::Dependencies(dependency) => {
                matches!(dependency.selection, MapSelectionKey::Direction { .. })
            }
            Self::DefinitionIdentity { .. }
            | Self::Parts { .. }
            | Self::Cycles { .. }
            | Self::Gaps { .. }
            | Self::GapEvidence { .. }
            | Self::FileDefinitions { .. }
            | Self::Outline { .. } => false,
        }
    }
}

#[derive(Debug, Deserialize, Tsify)]
pub struct MapDependencyRequest {
    selection: MapSelectionKey,
    incoming: bool,
    offset: usize,
    group: Option<MapDependencyGroupKey>,
    #[serde(default)]
    grouping: Option<MapEvidenceGrouping>,
    /// Keeps only references to or from one part that `Parts` lists for the selection.
    #[serde(default)]
    part: Option<MapKey>,
}

#[derive(Debug, Clone, Copy, Deserialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum MapEvidenceGrouping {
    DependingFile,
    ReferencedDefinition,
}

impl From<MapEvidenceGrouping> for DependencyGrouping {
    fn from(value: MapEvidenceGrouping) -> Self {
        match value {
            MapEvidenceGrouping::DependingFile => Self::DependingFile,
            MapEvidenceGrouping::ReferencedDefinition => Self::ReferencedDefinition,
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct MapCounts {
    files: usize,
    definitions: usize,
}

impl From<ItemCounts> for MapCounts {
    fn from(counts: ItemCounts) -> Self {
        Self {
            files: counts.files,
            definitions: counts.definitions,
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct MapCard {
    pub key: MapKey,
    pub parent: Option<MapKey>,
    pub expanded: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counts: Option<MapCounts>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_gap: Option<crate::dto::ScopeGap>,
    pub(crate) definition: Option<definitions::MapDefinition>,
}

impl From<gosanja_viewer_model::structure::summary::MapItem<'_>> for MapCard {
    fn from(row: gosanja_viewer_model::structure::summary::MapItem<'_>) -> Self {
        Self {
            key: row.id.into(),
            parent: row.parent.map(Into::into),
            expanded: row.expanded,
            counts: (row.scope_gap.is_none() || row.counts.files > 0).then(|| row.counts.into()),
            scope_gap: row.scope_gap.map(Into::into),
            definition: None,
        }
    }
}

#[derive(Debug, Default, Serialize, Tsify)]
pub struct MapSceneCardDetails {
    recorded_gaps: usize,
    hidden_test_files: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    representative_file: Option<String>,
    /// What a declared module is responsible for.
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    policy_frame: Option<MapPolicyFrame>,
}

#[derive(Debug, Serialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum MapPolicyFrame {
    Fixed,
    Collapsed,
    Expanded,
}

#[derive(Debug, Serialize, Tsify)]
pub struct MapCycleAnalysis {
    excluded_kinds: Vec<&'static str>,
    splits: Vec<MapCycleSplit>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct MapCycleSplit {
    /// Index in the directions of this scene.
    direction: usize,
    references: usize,
    lost_pairs: usize,
}

#[derive(Debug, Serialize, Tsify)]
pub struct MapDirectionRow {
    pub key: MapDirectionKey,
    pub references: usize,
    pub policy: Option<MapPolicyDirection>,
}

impl From<&FilteredDependency<'_>> for MapDirectionRow {
    fn from(row: &FilteredDependency<'_>) -> Self {
        Self {
            key: MapDirectionKey {
                from: row.from.into(),
                to: row.to.into(),
            },
            references: row.references(),
            policy: None,
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum MapPolicyVerdict {
    Allowed,
    TestOnly,
    Violation,
    Held,
}

#[derive(Debug, Serialize, Tsify)]
pub struct MapPolicyDirection {
    verdict: Option<MapPolicyVerdict>,
    references: Option<String>,
    unplaced: Option<String>,
    forbidden_with_test_permission: bool,
    locations: Vec<Location>,
    /// Sites behind `locations`, which names a line once however many it holds.
    listed_sites: usize,
    /// Sites the report counted without recording where they are.
    remaining_sites: usize,
    observations: Vec<MapPolicyObservation>,
}

#[derive(Debug, Serialize, Tsify)]
struct MapPolicyObservation {
    #[tsify(type = "'production' | 'test' | 'all'")]
    scope: &'static str,
    #[tsify(type = "'placed' | 'unresolved-external'")]
    kind: &'static str,
    references: String,
    held: bool,
}

#[derive(Debug, Serialize, Tsify)]
pub struct MapCycleRow {
    id: String,
    directory: String,
    files: usize,
}

impl From<Cycle<'_, '_>> for MapCycleRow {
    fn from(cycle: Cycle<'_, '_>) -> Self {
        Self {
            id: cycle.id(),
            directory: cycle.directory().into(),
            files: cycle.files().len(),
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct MapGapPlace {
    #[tsify(type = "string")]
    kind: GapKind,
    file: Option<String>,
    rows: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    codes: Vec<String>,
}

#[derive(Debug, Deserialize, Tsify)]
pub struct MapGapKey {
    #[tsify(type = "string")]
    kind: GapKind,
    file: Option<String>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct MapGapEvidence {
    file: Option<String>,
    gap_info: crate::dto::GapInfo,
    location: Option<Location>,
    provenance: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    scope_gap: Option<crate::dto::ScopeGap>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct MapOutlineRow {
    key: String,
    incoming: usize,
    outgoing: usize,
    location: Option<Location>,
    parent: Option<MapOutlineParent>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct MapOutlineParent {
    key: String,
    name: String,
}

#[derive(Debug, Deserialize, Tsify)]
pub struct MapLegacySelection {
    pub scope: StructureScope,
    pub groups: Vec<String>,
    pub from: String,
    pub to: String,
    pub site: Option<usize>,
    pub role: Option<StructureRole>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct MapGroupRow {
    #[serde(skip_serializing_if = "Option::is_none")]
    counts_in_cycle: Option<bool>,
    key: MapDependencyGroupKey,
    label: Option<String>,
    references: usize,
    unlocated: usize,
    unplaced_targets: usize,
    roles: Vec<MapRoleCount>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct MapRoleCount {
    #[tsify(type = "string | undefined")]
    role: Option<RefRole>,
    references: usize,
    unlocated: usize,
}

#[derive(Debug, Serialize, Tsify)]
pub struct MapSiteRow {
    #[serde(skip_serializing_if = "Option::is_none")]
    counts_in_cycle: Option<bool>,
    location: Option<Location>,
    target: Option<Location>,
    from: String,
    to: String,
    provenance: String,
    target_identity: Option<String>,
    definition: Option<definitions::MapDefinitionSite>,
}

#[derive(Debug, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum MapReply {
    Scene {
        cards: Vec<MapCard>,
        card_details: Vec<MapSceneCardDetails>,
        directions: Vec<MapDirectionRow>,
        counts: MapCounts,
        #[serde(skip_serializing_if = "Option::is_none")]
        scope_gap: Option<Box<crate::dto::ScopeGap>>,
        gaps: usize,
        gap_kinds: Vec<MapGapPlace>,
        depended_files: Vec<SummaryRank>,
        test_files_available: bool,
        hidden_test_files: usize,
        hidden_test_definitions: Option<usize>,
        hidden_snapshot_test_files: usize,
        hidden_test_directions: usize,
        hidden_role_directions: usize,
        hidden_minimum_directions: usize,
        hidden_directions: usize,
        eligible_directions: usize,
        maximum_references: usize,
        active_rule: Option<String>,
        policy_count_basis: Option<ReportCountBasis>,
        expired_cycle: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        cycle_analysis: Option<Box<MapCycleAnalysis>>,
        definition_file: Option<Box<definitions::MapDefinitionFile>>,
    },
    Cycles {
        rows: Vec<MapCycleRow>,
        next: Option<usize>,
    },
    Gaps {
        rows: Vec<MapGapPlace>,
        next: Option<usize>,
        total: usize,
    },
    GapEvidence {
        rows: Vec<MapGapEvidence>,
        next: Option<usize>,
        total: usize,
    },
    FileDefinitions {
        hidden: bool,
        view: Box<crate::dto::View>,
    },
    Outline {
        rows: Vec<MapOutlineRow>,
    },
    Neighborhood {
        rows: Vec<MapDirectionRow>,
        items: usize,
        references: usize,
        outside_references: Option<usize>,
    },
    Neighborhoods {
        incoming: MapNeighborhood,
        outgoing: MapNeighborhood,
    },
    Dependencies {
        rows: Vec<MapGroupRow>,
        references: usize,
        unlocated: usize,
        unplaced_targets: usize,
        roles: Vec<MapRoleCount>,
        next: Option<usize>,
        total: usize,
    },
    Sites {
        rows: Vec<MapSiteRow>,
        roles: Vec<MapRoleCount>,
        next: Option<usize>,
        total: usize,
    },
    Parts(parts::MapParts),
    PolicyDirection {
        evidence: MapPolicyDirection,
    },
    RestoredLegacy {
        direction: Option<MapDirectionKey>,
        location: Option<Location>,
    },
    DefinitionIdentity {
        definition: definitions::MapDefinition,
    },
}

#[derive(Debug, Serialize, Tsify)]
pub struct MapNeighborhood {
    rows: Vec<MapDirectionRow>,
    items: usize,
    references: usize,
    outside_references: Option<usize>,
}

#[expect(
    clippy::too_many_lines,
    reason = "dispatches the map actions for one selected view"
)]
pub(crate) fn project(
    snapshot: &SnapshotModel,
    reported: Option<&ReportedSnapshot>,
    request: &MapRequest,
) -> Result<MapReply, SummaryError> {
    if let MapAction::DefinitionIdentity { path, key } = &request.action {
        return definitions::identity(snapshot, path, key);
    }
    let (parent, cycle, file_scope) = request.scope.parts();
    let active_report =
        reported.filter(|report| report.policy_availability() == PolicyAvailability::Verified);
    let active_rule = active_report.and_then(|report| match parent {
        MapParentScope::PolicyModule { rule, .. } => Some(rule.as_str()),
        _ => request
            .policy_rule
            .as_deref()
            .or_else(|| report.policy_rule_names().next()),
    });
    let report = active_report.zip(active_rule);
    {
        let summary = if let Some((report, rule)) = active_report.zip(active_rule) {
            report.summary(rule)?
        } else {
            snapshot.summary(SummaryOptions::default())?
        };
        let tests = if request.hide_tests && summary.test_files_available() {
            ReferenceFilter::ExcludeTests
        } else {
            ReferenceFilter::All
        };
        let basis = parts::PartBasis {
            summary: &summary,
            tests,
            roles: &request.roles,
        };
        match &request.action {
            MapAction::Parts { selection } => {
                return parts::relations(snapshot, basis, report, selection);
            }
            MapAction::Dependencies(dependency) => {
                if let Some(part) = &dependency.part {
                    return parts::dependencies(snapshot, basis, dependency, part);
                }
            }
            _ => {}
        }
        let parent_view = summary.view(parent.native(), tests)?;
        let chosen_cycle = cycle.and_then(|id| parent_view.cycle_by_id(id));
        let cycle_view = chosen_cycle.as_ref().map(Cycle::view);
        let view = cycle_view.as_ref().unwrap_or(&parent_view);
        if let Some((path, file)) = file_scope {
            return definitions::project(
                snapshot,
                view,
                summary.test_files_available(),
                active_rule,
                path,
                file,
                request,
            );
        }
        let grouping = if cycle_view.is_some() {
            MapGrouping::Files
        } else if active_rule.is_some() && matches!(parent, MapParentScope::Snapshot) {
            MapGrouping::PolicyModules
        } else {
            MapGrouping::Children
        };
        let expanded = match &request.expanded {
            Some(keys) => keys.iter().filter_map(MapKey::native).collect(),
            None if request.action.draws_cards() => view.lone_containers(grouping),
            None => Vec::new(),
        };
        let query = MapQuery {
            grouping,
            expanded: &expanded,
            filter: MapFilter {
                roles: &request.roles,
                minimum_references: request.minimum_references,
            },
        };
        match &request.action {
            MapAction::DefinitionIdentity { .. } | MapAction::Parts { .. } => {
                Err(SummaryError::UnknownScope)
            }
            MapAction::Scene => scene(
                &summary,
                view,
                query,
                tests,
                report,
                cycle.is_some() && chosen_cycle.is_none(),
            ),
            MapAction::Cycles { offset } => {
                let page = view.cycles(page(*offset))?;
                Ok(MapReply::Cycles {
                    rows: page.items.into_iter().map(MapCycleRow::from).collect(),
                    next: page.next_offset,
                })
            }
            MapAction::Gaps { offset, gap_kind } => gap_page(view, *gap_kind, *offset),
            MapAction::GapEvidence { offset, group } => {
                gap_evidence(snapshot, view, group, *offset)
            }
            MapAction::FileDefinitions { path, offset } => {
                let hidden = view.hides_file(path);
                let visibility = snapshot.test_visibility(if request.hide_tests && !hidden {
                    TestView::HideTests
                } else {
                    TestView::Include
                });
                let detail = crate::query::file(snapshot, path, &visibility, page(*offset), hidden);
                Ok(MapReply::FileDefinitions {
                    hidden,
                    view: Box::new(detail),
                })
            }
            MapAction::Outline { keys } => outline(snapshot, view, keys, &request.roles),
            MapAction::Neighborhood { item, incoming } => {
                neighborhood(view, query, item, Some(*incoming), report)
            }
            MapAction::Neighborhoods { item } => neighborhood(view, query, item, None, report),
            MapAction::RestoreLegacy { bookmark } => {
                restore_legacy(snapshot, view, query, request.hide_tests, bookmark)
            }
            MapAction::Dependencies(dependency) => match &dependency.selection {
                MapSelectionKey::Boundary { scope } => dependency_page(
                    snapshot,
                    &summary.view(scope.native(), tests)?,
                    query,
                    dependency,
                ),
                MapSelectionKey::PolicyDirection { rule, from, to } => active_report
                    .and_then(|report| {
                        report.with_policy_rule(rule, |policy| policy_evidence(policy, from, to))
                    })
                    .map(|evidence| MapReply::PolicyDirection { evidence })
                    .ok_or(SummaryError::UnknownScope),
                _ => dependency_page(snapshot, view, query, dependency),
            },
        }
    }
}

fn outline(
    snapshot: &SnapshotModel,
    view: &SummaryView<'_, '_>,
    keys: &[String],
    roles: &[RefRole],
) -> Result<MapReply, SummaryError> {
    let rows = keys
        .iter()
        .take(PageRequest::default().limit)
        .map(|key| {
            let selection = DependencySelection::Definition(key);
            let incoming = view
                .filtered_dependencies(
                    selection,
                    Direction::Incoming,
                    DependencyGrouping::DependingFile,
                    roles,
                )?
                .references;
            let outgoing = view
                .filtered_dependencies(
                    selection,
                    Direction::Outgoing,
                    DependencyGrouping::ReferencedDefinition,
                    roles,
                )?
                .references;
            let entity = snapshot.entity(key).detail.map(|detail| detail.row);
            let location = entity.and_then(|row| row.def.as_ref()).map(|definition| {
                Location::range(&definition.file, definition.body.unwrap_or(definition.name))
                    .with_kind(LocationKind::Definition)
            });
            let parent = entity
                .filter(|row| {
                    row.kind
                        .as_deref()
                        .is_some_and(|kind| kind.ends_with(":field"))
                })
                .and_then(|row| row.parent.as_deref())
                .and_then(|parent| snapshot.entity(parent).detail)
                .filter(|detail| {
                    detail
                        .row
                        .kind
                        .as_deref()
                        .is_some_and(|kind| kind.ends_with(":struct"))
                })
                .map(|detail| MapOutlineParent {
                    key: detail.row.key.clone(),
                    name: detail.row.name.clone(),
                });
            Ok(MapOutlineRow {
                key: key.clone(),
                incoming,
                outgoing,
                location,
                parent,
            })
        })
        .collect::<Result<_, SummaryError>>()?;
    Ok(MapReply::Outline { rows })
}

fn restore_legacy(
    snapshot: &SnapshotModel,
    view: &SummaryView<'_, '_>,
    query: MapQuery<'_>,
    hide_tests: bool,
    bookmark: &MapLegacySelection,
) -> Result<MapReply, SummaryError> {
    let matches = |item: MapItemId<'_>, key: &str| match item {
        MapItemId::Directory(path)
        | MapItemId::File(path)
        | MapItemId::ModuleDirectory { path, .. } => key.strip_prefix("path:") == Some(path),
        MapItemId::PolicyModule(_) => false,
    };
    let map = view.filtered_map(query);
    let Some(direction) = map.dependencies.iter().find(|direction| {
        matches(direction.from, &bookmark.from) && matches(direction.to, &bookmark.to)
    }) else {
        return Ok(MapReply::RestoredLegacy {
            direction: None,
            location: None,
        });
    };
    let mut location = None;
    if let Some(saved) = structure_view::restore_site(snapshot, bookmark, hide_tests)
        .ok()
        .flatten()
    {
        let mut offset = 0;
        let mut found = 0;
        loop {
            let sites = direction.evidence(page(offset))?;
            for site in sites.items {
                if site.from == saved.from
                    && site.to == saved.to
                    && site.provenance == saved.provenance
                    && Location::range(site.site.site.file(), site.site.site.range())
                        .with_kind(LocationKind::Reference)
                        == saved.location
                    && site.site.target.map(|target| {
                        Location::range(target.file, target.range)
                            .with_kind(LocationKind::Definition)
                    }) == saved.target
                {
                    found += 1;
                }
            }
            let Some(next) = sites.next_offset else {
                break;
            };
            offset = next;
        }
        if found == 1 {
            location = Some(saved.location);
        }
    }
    Ok(MapReply::RestoredLegacy {
        direction: Some(MapDirectionKey {
            from: direction.from.into(),
            to: direction.to.into(),
        }),
        location,
    })
}

fn gap_page(
    view: &SummaryView<'_, '_>,
    kind: Option<GapKind>,
    offset: usize,
) -> Result<MapReply, SummaryError> {
    let page = if let Some(kind) = kind {
        view.gap_files(kind, PageRequest { offset, limit: 10 })?
    } else {
        view.gap_places(page(offset))?
    };
    Ok(MapReply::Gaps {
        rows: page
            .items
            .into_iter()
            .map(|row| MapGapPlace {
                kind: row.kind,
                file: row.file.map(str::to_owned),
                rows: row.rows,
                codes: Vec::new(),
            })
            .collect(),
        next: page.next_offset,
        total: page.total,
    })
}

fn gap_evidence(
    snapshot: &SnapshotModel,
    view: &SummaryView<'_, '_>,
    group: &MapGapKey,
    offset: usize,
) -> Result<MapReply, SummaryError> {
    let evidence = view.gap_file_rows(group.kind, group.file.as_deref(), page(offset))?;
    let missing = snapshot.unavailable_scopes();
    Ok(MapReply::GapEvidence {
        rows: evidence
            .items
            .into_iter()
            .map(|row| MapGapEvidence {
                file: row.file.map(str::to_owned),
                location: Location::gap(row.row),
                provenance: row.row.src.clone(),
                gap_info: row.row.into(),
                scope_gap: row
                    .row
                    .scope
                    .as_deref()
                    .and_then(|id| missing.iter().find(|scope| scope.scope == id))
                    .filter(|_| row.row.gap == GapKind::ScopeUnavailable)
                    .copied()
                    .map(Into::into),
            })
            .collect(),
        next: evidence.next_offset,
        total: evidence.total,
    })
}

fn cycle_analysis(
    view: &SummaryView<'_, '_>,
    filter: MapFilter<'_>,
    dependencies: &[FilteredDependency<'_>],
) -> Option<Box<MapCycleAnalysis>> {
    // A role or minimum can hide part of the direction a split would remove.
    if !filter.roles.is_empty() || filter.minimum_references > 1 {
        return None;
    }
    let splits = view.cycle_splits()?;
    let ids: BTreeMap<_, _> = dependencies
        .iter()
        .enumerate()
        .map(|(id, edge)| ((edge.from, edge.to), id))
        .collect();
    Some(Box::new(MapCycleAnalysis {
        excluded_kinds: view.cycle_excluded_kinds().to_vec(),
        splits: splits
            .into_iter()
            .map(|split| MapCycleSplit {
                direction: ids[&(MapItemId::File(split.from), MapItemId::File(split.to))],
                references: split.references,
                lost_pairs: split.lost_pairs,
            })
            .collect(),
    }))
}

fn scene(
    summary: &Summary<'_>,
    view: &SummaryView<'_, '_>,
    query: MapQuery<'_>,
    tests: ReferenceFilter,
    report: Option<(&ReportedSnapshot, &str)>,
    expired_cycle: bool,
) -> Result<MapReply, SummaryError> {
    let hidden_snapshot_test_files = if matches!(tests, ReferenceFilter::ExcludeTests) {
        summary.view(Scope::Snapshot, tests)?.hidden_test_files()
    } else {
        0
    };
    let filtered = view.filtered_map(query);
    let hidden_directions = filtered.hidden.tests.dependencies
        + filtered.hidden.roles.dependencies
        + filtered.hidden.minimum_references.dependencies;
    let eligible_directions = filtered.dependencies.len() + hidden_directions;
    let maximum_references = filtered
        .dependencies
        .iter()
        .map(FilteredDependency::references)
        .max()
        .unwrap_or(1);
    let gap_kinds = view.gap_kinds();
    let depended_files = if query.grouping == MapGrouping::Files {
        Vec::new()
    } else {
        let request = PageRequest {
            limit: SHOWN_DEPENDED_FILES,
            ..PageRequest::default()
        };
        let ranked = view.filtered_file_fan_in(query.filter.roles, request)?;
        ranked.items.into_iter().map(SummaryRank::from).collect()
    };
    let details = view.map_card_details(query);
    let card_details = filtered
        .items
        .iter()
        .map(|item| {
            let detail = details.get(&item.id).copied().unwrap_or_default();
            MapSceneCardDetails {
                recorded_gaps: detail.recorded_gaps,
                hidden_test_files: detail.hidden_test_files,
                representative_file: detail.representative_file.map(str::to_owned),
                description: parts::description(report.map(|(report, _)| report), item.id),
                policy_frame: None,
            }
        })
        .collect();
    let mut result = MapReply::Scene {
        card_details,
        cards: filtered.items.into_iter().map(MapCard::from).collect(),
        directions: filtered
            .dependencies
            .iter()
            .map(MapDirectionRow::from)
            .collect(),
        counts: view.counts().into(),
        scope_gap: view
            .selected_scope_gap()
            .map(|scope| Box::new(scope.into())),
        test_files_available: summary.test_files_available(),
        gaps: gap_kinds.iter().map(|row| row.rows).sum(),
        gap_kinds: gap_kinds
            .into_iter()
            .map(|row| MapGapPlace {
                kind: row.kind,
                file: None,
                rows: row.rows,
                codes: row.codes,
            })
            .collect(),
        depended_files,
        hidden_test_files: filtered.hidden.tests.files,
        hidden_test_definitions: None,
        hidden_snapshot_test_files,
        hidden_test_directions: filtered.hidden.tests.dependencies,
        hidden_role_directions: filtered.hidden.roles.dependencies,
        hidden_minimum_directions: filtered.hidden.minimum_references.dependencies,
        hidden_directions,
        eligible_directions,
        maximum_references,
        active_rule: report.map(|(_, name)| name.into()),
        policy_count_basis: report
            .and_then(|(report, name)| report.policy_count_basis(name))
            .map(ReportCountBasis::from),
        expired_cycle,
        cycle_analysis: cycle_analysis(view, query.filter, &filtered.dependencies),
        definition_file: None,
    };
    if let Some((report, rule)) = report.filter(|_| query.grouping == MapGrouping::PolicyModules) {
        report
            .with_policy_rule(rule, |policy| {
                apply_policy(summary, tests, policy, &mut result)
            })
            .transpose()?;
    }
    Ok(result)
}

fn neighborhood(
    view: &SummaryView<'_, '_>,
    query: MapQuery<'_>,
    item: &MapKey,
    incoming: Option<bool>,
    report: Option<(&ReportedSnapshot, &str)>,
) -> Result<MapReply, SummaryError> {
    let native_item = item.native().ok_or(SummaryError::UnknownScope)?;
    if let MapKey::File { path } = item {
        view.item_counts(DependencySelection::File(path))?;
    }
    let map = view.filtered_map(query);
    let summarize =
        |policy: Option<PolicyRule<'_>>| {
            let mut parents: BTreeMap<_, _> = map
                .items
                .iter()
                .filter_map(|row| row.parent.map(|parent| (row.id, parent)))
                .collect();
            if let Some(policy) = policy {
                parents.extend(policy_directories(policy).into_iter().map(|(name, path)| {
                    (MapItemId::PolicyModule(name), MapItemId::Directory(path))
                }));
            }
            let inside: BTreeSet<_> = map
                .items
                .iter()
                .map(|row| row.id)
                .filter(|&id| {
                    std::iter::successors(Some(id), |id| parents.get(id).copied())
                        .any(|ancestor| ancestor == native_item)
                })
                .collect();
            let (outside_in, outside_out) = view.outside_references(query, &inside);
            let describe = |incoming| {
                neighborhood_rows(
                    incoming,
                    &map.dependencies,
                    &inside,
                    if incoming { outside_in } else { outside_out },
                )
            };
            if let Some(incoming) = incoming {
                let MapNeighborhood {
                    rows,
                    items,
                    references,
                    outside_references,
                } = describe(incoming);
                Ok(MapReply::Neighborhood {
                    rows,
                    items,
                    references,
                    outside_references,
                })
            } else {
                Ok(MapReply::Neighborhoods {
                    incoming: describe(true),
                    outgoing: describe(false),
                })
            }
        };
    if let Some((report, rule)) = report.filter(|_| query.grouping == MapGrouping::PolicyModules) {
        report
            .with_policy_rule(rule, |policy| summarize(Some(policy)))
            .ok_or(SummaryError::UnknownPolicyRule)?
    } else {
        summarize(None)
    }
}

fn neighborhood_rows(
    incoming: bool,
    directions: &[FilteredDependency<'_>],
    inside: &BTreeSet<MapItemId<'_>>,
    outside: usize,
) -> MapNeighborhood {
    let mut outside_items = BTreeSet::new();
    let mut rows: Vec<_> = directions
        .iter()
        .filter_map(|row| {
            let (selected, outside) = if incoming {
                (row.to, row.from)
            } else {
                (row.from, row.to)
            };
            if inside.contains(&selected) && !inside.contains(&outside) {
                outside_items.insert(outside);
                Some(MapDirectionRow::from(row))
            } else {
                None
            }
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.references));
    let references = rows.iter().map(|row| row.references).sum();
    MapNeighborhood {
        items: outside_items.len(),
        rows,
        references,
        outside_references: Some(outside),
    }
}

fn policy_directories(policy: PolicyRule<'_>) -> BTreeMap<&str, &str> {
    policy
        .groups
        .iter()
        .filter_map(|group| {
            let (path, _) = group.files.first()?.split_once('/')?;
            group
                .files
                .iter()
                .all(|file| {
                    file.split_once('/')
                        .is_some_and(|(folder, _)| folder == path)
                })
                .then_some((group.name, path))
        })
        .collect()
}

fn apply_policy(
    summary: &Summary<'_>,
    tests: ReferenceFilter,
    policy: PolicyRule<'_>,
    scene: &mut MapReply,
) -> Result<(), SummaryError> {
    let MapReply::Scene {
        cards,
        card_details,
        directions,
        ..
    } = scene
    else {
        return Ok(());
    };
    let groups = policy_directories(policy);
    let mut frames = BTreeSet::new();
    let mut directories = BTreeMap::new();
    for (index, MapCard { key, parent, .. }) in cards.iter_mut().enumerate() {
        match key {
            MapKey::Directory { path } => {
                directories.insert(path.clone(), index);
            }
            MapKey::PolicyModule { name } => {
                if let Some(&path) = groups.get(name.as_str()) {
                    *parent = Some(MapKey::Directory { path: path.into() });
                    frames.insert(path);
                }
            }
            _ => {}
        }
    }
    for path in frames {
        let view = summary.view(Scope::Directory(path), tests)?;
        let recorded_gaps = view.gap_kinds().iter().map(|entry| entry.rows).sum();
        let hidden_test_files = view.hidden_test_files();
        let counts = view.counts().into();
        if let Some(&index) = directories.get(path) {
            let card = &mut cards[index];
            let detail = &mut card_details[index];
            detail.recorded_gaps = recorded_gaps;
            detail.hidden_test_files = hidden_test_files;
            detail.policy_frame = Some(if card.expanded {
                MapPolicyFrame::Expanded
            } else {
                MapPolicyFrame::Collapsed
            });
            card.expanded = true;
            card.counts = Some(counts);
        } else {
            cards.push(MapCard {
                key: MapKey::Directory { path: path.into() },
                parent: None,
                expanded: true,
                counts: Some(counts),
                scope_gap: None,
                definition: None,
            });
            card_details.push(MapSceneCardDetails {
                recorded_gaps,
                hidden_test_files,
                representative_file: None,
                description: None,
                policy_frame: Some(MapPolicyFrame::Fixed),
            });
        }
    }
    for row in directions {
        if let (MapKey::PolicyModule { name: from }, MapKey::PolicyModule { name: to }) =
            (&row.key.from, &row.key.to)
        {
            row.policy = Some(policy_evidence(policy, from, to));
        }
    }
    Ok(())
}

fn policy_evidence(policy: PolicyRule<'_>, from: &str, to: &str) -> MapPolicyDirection {
    let declared = policy
        .declarations
        .iter()
        .find(|row| row.from == from && row.to == to);
    let forbidden = policy.forbidden_direction_counts(from, to);
    let (references, unplaced) = if let Some(counts) = forbidden {
        (counts.references, counts.unresolved_references)
    } else {
        (
            declared.map(|row| row.references),
            declared.map(|row| row.unresolved_references),
        )
    };
    let matching = policy
        .violations
        .iter()
        .flat_map(|row| std::iter::once(&row.direction).chain(row.cycle))
        .filter(|row| row.from == from && row.to == to);
    let mut locations = Vec::new();
    let mut listed_sites = 0;
    let mut remaining_sites = 0;
    let mut scopes = BTreeSet::new();
    for row in matching {
        // A cycle names its closing direction again among its edges.
        if !scopes.insert(row.scope) {
            continue;
        }
        listed_sites += row.sites.len();
        remaining_sites += row.remaining_sites;
        // A report counts lines from 1, a source location from 0.
        locations.extend(row.sites.iter().map(|site| Location {
            file: site.file.into(),
            line: site.line - 1,
            kind: Some(LocationKind::Reference),
            column: None,
            end: None,
        }));
    }
    locations.sort_unstable();
    locations.dedup();
    let verdict = if !scopes.is_empty() {
        Some(MapPolicyVerdict::Violation)
    } else if policy.held || declared.is_some_and(|row| row.evidence_held) {
        Some(MapPolicyVerdict::Held)
    } else {
        declared.map(|row| match row.permission {
            PermissionScope::All => MapPolicyVerdict::Allowed,
            PermissionScope::Test => MapPolicyVerdict::TestOnly,
        })
    };
    MapPolicyDirection {
        verdict,
        references: references.map(|count| count.to_string()),
        unplaced: unplaced.map(|count| count.to_string()),
        forbidden_with_test_permission: forbidden.is_some_and(|row| row.test_only_permission),
        locations,
        listed_sites,
        remaining_sites,
        observations: policy
            .observations
            .iter()
            .filter(|row| row.from == from && row.to == to)
            .map(|row| MapPolicyObservation {
                scope: match row.scope {
                    EvidenceScope::Production => "production",
                    EvidenceScope::Test => "test",
                    EvidenceScope::All => "all",
                },
                kind: match row.kind {
                    ObservationKind::Placed => "placed",
                    ObservationKind::UnresolvedExternal => "unresolved-external",
                },
                references: row.references.to_string(),
                held: row.evidence_held,
            })
            .collect(),
    }
}

fn dependency_page(
    snapshot: &SnapshotModel,
    view: &SummaryView<'_, '_>,
    query: MapQuery<'_>,
    request: &MapDependencyRequest,
) -> Result<MapReply, SummaryError> {
    let (direction, default_grouping) =
        if request.incoming || matches!(request.selection, MapSelectionKey::Direction { .. }) {
            (Direction::Incoming, DependencyGrouping::DependingFile)
        } else {
            (
                Direction::Outgoing,
                DependencyGrouping::ReferencedDefinition,
            )
        };
    let grouping = request.grouping.map_or(default_grouping, Into::into);
    let filtered;
    let standalone =
        |selected| view.filtered_dependencies(selected, direction, grouping, query.filter.roles);
    let dependencies = match &request.selection {
        MapSelectionKey::Direction { direction } => {
            let from = direction.from.native().ok_or(SummaryError::UnknownScope)?;
            let to = direction.to.native().ok_or(SummaryError::UnknownScope)?;
            filtered = view.filtered_map(query);
            filtered
                .dependencies
                .iter()
                .find(|row| row.from == from && row.to == to)
                .ok_or(SummaryError::UnknownScope)?
                .grouped(grouping)
        }
        MapSelectionKey::Scope | MapSelectionKey::Boundary { .. } => {
            standalone(DependencySelection::Scope)?
        }
        MapSelectionKey::File { path } => standalone(DependencySelection::File(path))?,
        MapSelectionKey::Definition { key } => standalone(DependencySelection::Definition(key))?,
        MapSelectionKey::PolicyDirection { .. } | MapSelectionKey::DefinitionGroup { .. } => {
            return Err(SummaryError::UnknownScope);
        }
    };
    paged_dependencies(
        snapshot,
        matches!(request.selection, MapSelectionKey::Direction { .. }).then_some(view),
        &dependencies,
        request.group.as_ref(),
        request.offset,
    )
}

fn role_counts(
    counts: Vec<gosanja_viewer_model::structure::summary::DependencyRoleCount>,
) -> Vec<MapRoleCount> {
    counts
        .into_iter()
        .map(|row| MapRoleCount {
            role: row.role,
            references: row.references,
            unlocated: row.unlocated,
        })
        .collect()
}

pub(crate) fn paged_dependencies(
    snapshot: &SnapshotModel,
    direction_view: Option<&SummaryView<'_, '_>>,
    dependencies: &Dependencies<'_>,
    group: Option<&MapDependencyGroupKey>,
    offset: usize,
) -> Result<MapReply, SummaryError> {
    if let Some(group) = group {
        let mut start = 0;
        loop {
            let groups = dependencies.groups(page(start))?;
            if let Some(entry) = groups
                .items
                .into_iter()
                .find(|entry| MapDependencyGroupKey::from(entry.item) == *group)
            {
                let sites = entry.evidence(page(offset))?;
                return Ok(MapReply::Sites {
                    rows: sites
                        .items
                        .into_iter()
                        .map(|row| MapSiteRow {
                            counts_in_cycle: direction_view
                                .and_then(|view| view.counts_in_cycle(row.to)),
                            location: row.site.map(|site| {
                                Location::range(site.file(), site.range())
                                    .with_kind(LocationKind::Reference)
                            }),
                            target: row.target.map(|target| {
                                Location::range(target.file, target.range)
                                    .with_kind(LocationKind::Definition)
                            }),
                            from: row.from.into(),
                            to: row.to.into(),
                            provenance: row.provenance.into(),
                            target_identity: row.target.map(|_| {
                                gosanja_viewer_model::structure::summary::definition_identity(
                                    row.to,
                                )
                            }),
                            definition: None,
                        })
                        .collect(),
                    next: sites.next_offset,
                    total: sites.total,
                    roles: role_counts(entry.role_counts()),
                });
            }
            start = groups.next_offset.ok_or(SummaryError::UnknownScope)?;
        }
    }
    let groups = dependencies.groups(page(offset))?;
    Ok(MapReply::Dependencies {
        rows: groups
            .items
            .into_iter()
            .map(|row| MapGroupRow {
                counts_in_cycle: match row.item {
                    DependencyItem::DependingFile(_) => None,
                    DependencyItem::ReferencedDefinition(key)
                    | DependencyItem::UnplacedTarget(key) => {
                        direction_view.and_then(|view| view.counts_in_cycle(key))
                    }
                },
                key: row.item.into(),
                label: match row.item {
                    DependencyItem::DependingFile(path) => path.map(str::to_owned),
                    DependencyItem::ReferencedDefinition(key)
                    | DependencyItem::UnplacedTarget(key) => snapshot
                        .entity(key)
                        .detail
                        .map(|detail| detail.row.name.clone())
                        .or_else(|| Some(key.into())),
                },
                references: row.references,
                unlocated: row.unlocated,
                unplaced_targets: row.unplaced_targets,
                roles: role_counts(row.role_counts()),
            })
            .collect(),
        references: dependencies.references,
        unlocated: dependencies.unlocated,
        unplaced_targets: dependencies.unplaced_targets,
        roles: role_counts(dependencies.role_counts()),
        next: groups.next_offset,
        total: groups.total,
    })
}

fn page(offset: usize) -> PageRequest {
    PageRequest {
        offset,
        ..PageRequest::default()
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use gosanja_viewer_model::structure::summary::{
        EvidenceScope, FilteredDependency, GroupMembership, PolicyModule, PolicyRuleKind,
        PolicySite, PolicyStatus, PolicyViolation, ViolationDirection, ViolationKind,
    };
    use gosanja_viewer_model::{Limits, SnapshotBuilder, Table};

    use super::{
        MapCard, MapGrouping, MapItemId, MapKey, MapPolicyFrame, MapQuery, MapReply, PolicyRule,
        ReferenceFilter, Scope, SummaryOptions, apply_policy, neighborhood, policy_evidence, scene,
    };

    #[test]
    fn violation_evidence_counts_each_scope_once_and_names_a_shared_line_once() {
        let site = |line| PolicySite {
            file: "src/lib.rs",
            line,
        };
        let sites = [site(3), site(3), site(1)];
        let direction = |from, to, scope, remaining_sites| ViolationDirection {
            from,
            to,
            scope,
            sites: &sites,
            remaining_sites,
        };
        let closing = direction("entry", "views", EvidenceScope::All, 4);
        let cycle = [closing, direction("views", "entry", EvidenceScope::All, 8)];
        let rule = |violations| PolicyRule {
            policy_id: "fixture",
            name: "fixture",
            kind: PolicyRuleKind::NoCycleRegression,
            status: PolicyStatus::Violation,
            held: false,
            groups: &[],
            unassigned_files: &[],
            declarations: &[],
            observations: &[],
            violations,
        };
        let violation = |direction, cycle| PolicyViolation {
            kind: ViolationKind::CycleRegression,
            members: &[],
            direction,
            cycle,
            remaining_cycle_edges: 0,
        };

        let repeated = [violation(closing, &cycle[..])];
        let evidence = policy_evidence(rule(&repeated), "entry", "views");
        assert_eq!((evidence.listed_sites, evidence.remaining_sites), (3, 4));
        let lines: Vec<_> = evidence.locations.iter().map(|row| row.line).collect();
        assert_eq!(lines, [0, 2], "a report counts lines from 1");

        let scopes = [
            violation(
                direction("entry", "views", EvidenceScope::Production, 1),
                &[],
            ),
            violation(direction("entry", "views", EvidenceScope::Test, 2), &[]),
        ];
        let evidence = policy_evidence(rule(&scopes), "entry", "views");
        assert_eq!((evidence.listed_sites, evidence.remaining_sites), (6, 3));
    }

    #[test]
    fn a_directory_neighborhood_counts_lines_that_cross_its_children() {
        let fixtures =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/rust-flow/expected");
        let read = |name| fs::read(fixtures.join(name)).unwrap();
        let mut builder =
            SnapshotBuilder::begin(&read("manifest.json"), Limits::default()).unwrap();
        for table in Table::ALL {
            builder.read_table(table, &read(table.file_name())).unwrap();
        }
        let snapshot = builder.finish().unwrap();
        let summary = snapshot.summary(SummaryOptions::default()).unwrap();
        let view = summary.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
        let expanded = [MapItemId::Directory("app"), MapItemId::Directory("kit")];
        let query = MapQuery {
            expanded: &expanded,
            ..MapQuery::default()
        };
        let map = view.filtered_map(query);
        let expected: usize = map
            .dependencies
            .iter()
            .filter(|edge| {
                edge.from == MapItemId::Directory("app/src")
                    && edge.to == MapItemId::Directory("kit/src")
            })
            .map(FilteredDependency::references)
            .sum();
        assert!(expected > 0);
        let MapReply::Neighborhoods { incoming, .. } = neighborhood(
            &view,
            query,
            &MapKey::Directory { path: "kit".into() },
            None,
            None,
        )
        .unwrap() else {
            panic!("the query must return both directions")
        };
        assert_eq!(incoming.references, expected);
        assert_eq!(incoming.items, 1);
        assert_eq!(incoming.outside_references, Some(0));
        let hidden = MapQuery {
            filter: super::MapFilter {
                minimum_references: usize::MAX,
                ..Default::default()
            },
            ..query
        };
        let MapReply::Neighborhood {
            outside_references,
            references,
            ..
        } = neighborhood(
            &view,
            hidden,
            &MapKey::Directory { path: "kit".into() },
            Some(true),
            None,
        )
        .unwrap()
        else {
            panic!("expected one direction")
        };
        assert_eq!((references, outside_references), (0, Some(0)));
        for (root, incoming) in [("kit", true), ("app", false)] {
            let scoped = summary
                .view(Scope::Directory(root), ReferenceFilter::All)
                .unwrap();
            let folder = MapKey::Directory {
                path: format!("{root}/src"),
            };
            let MapReply::Neighborhood {
                outside_references,
                references,
                ..
            } = neighborhood(&scoped, MapQuery::default(), &folder, Some(incoming), None).unwrap()
            else {
                panic!("expected one direction")
            };
            assert_eq!(references, 0);
            assert_eq!(outside_references, Some(expected));
            let filtered = MapQuery {
                filter: super::MapFilter {
                    roles: &[super::RefRole::Render],
                    ..Default::default()
                },
                ..MapQuery::default()
            };
            let MapReply::Neighborhood {
                outside_references, ..
            } = neighborhood(&scoped, filtered, &folder, Some(incoming), None).unwrap()
            else {
                panic!("expected one direction")
            };
            assert_eq!(outside_references, Some(0));
        }
        let summary = snapshot
            .summary(SummaryOptions {
                test_files: Some(gosanja_viewer_model::structure::summary::PolicyTestFiles {
                    rule: "tests",
                    pattern: "app/**",
                    files: &["app/src/main.rs", "app/src/extra.rs"],
                }),
                ..SummaryOptions::default()
            })
            .unwrap();
        let scope = summary
            .view(Scope::Directory("kit"), ReferenceFilter::ExcludeTests)
            .unwrap();
        let MapReply::Neighborhoods { incoming, .. } = neighborhood(
            &scope,
            MapQuery::default(),
            &MapKey::Directory {
                path: "kit/src".into(),
            },
            None,
            None,
        )
        .unwrap() else {
            panic!("expected both directions")
        };
        assert_eq!(incoming.outside_references, Some(0));
    }

    #[test]
    fn the_first_map_opens_a_folder_that_holds_everything() {
        let load = |fixture: &str| {
            let tables = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures")
                .join(fixture)
                .join("expected");
            let read = |name| fs::read(tables.join(name)).unwrap();
            let mut builder =
                SnapshotBuilder::begin(&read("manifest.json"), Limits::default()).unwrap();
            for table in Table::ALL {
                builder.read_table(table, &read(table.file_name())).unwrap();
            }
            builder.finish().unwrap()
        };
        let snapshot = load("rust-flow");
        let map_of = |snapshot, request: serde_json::Value| {
            let request: super::MapRequest = serde_json::from_value(request).unwrap();
            let MapReply::Scene {
                cards,
                depended_files,
                ..
            } = super::project(snapshot, None, &request).unwrap()
            else {
                panic!("the query must return a scene")
            };
            let mut cards: Vec<_> = cards
                .iter()
                .map(|card| match card {
                    MapCard {
                        key: MapKey::Directory { path } | MapKey::File { path },
                        expanded,
                        ..
                    } => (path.clone(), *expanded),
                    _ => panic!("the fixture has no policy"),
                })
                .collect();
            cards.sort();
            (cards, serde_json::to_value(depended_files).unwrap())
        };
        let map = |request| map_of(&snapshot, request);
        let card = |path: &str, expanded| (path.to_owned(), expanded);
        let kit = serde_json::json!({ "kind": "directory", "path": "kit" });
        let action = serde_json::json!({ "kind": "scene" });

        let (cards, ranked) = map(serde_json::json!({ "scope": kit, "action": action }));
        assert_eq!(
            cards,
            [
                card("kit/src", true),
                card("kit/src/function_items.rs", false),
                card("kit/src/lib.rs", false),
            ]
        );
        assert_eq!(ranked[0]["item"], "kit/src/lib.rs");
        assert!(ranked[0]["files"].as_u64().unwrap() > 0);

        let (closed, _) =
            map(serde_json::json!({ "scope": kit, "expanded": [], "action": action }));
        assert_eq!(closed, [card("kit/src", false)]);

        let (root, _) =
            map(serde_json::json!({ "scope": { "kind": "snapshot" }, "action": action }));
        assert_eq!(
            root,
            [card("app", false), card("kit", false)],
            "a choice between folders stays closed"
        );

        let (_, unrelated) = map(serde_json::json!({
            "scope": kit, "roles": ["render"], "action": action
        }));
        assert_eq!(unrelated, serde_json::json!([]), "the kind filter applies");

        let nested = load("ts-flow");
        let (packages, _) = map_of(
            &nested,
            serde_json::json!({
                "scope": { "kind": "directory", "path": "packages" }, "action": action
            }),
        );
        assert_eq!(
            packages[..2],
            [card("packages/lib", true), card("packages/lib/src", true)],
            "folders that hold everything open down to the first choice"
        );
        assert!(packages.len() > 2);
    }

    #[test]
    fn policy_frame_keeps_the_native_directory_and_its_expansion() {
        let fixtures =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/rust-basic/expected");
        let read = |name| fs::read(fixtures.join(name)).unwrap();
        let mut builder =
            SnapshotBuilder::begin(&read("manifest.json"), Limits::default()).unwrap();
        for table in Table::ALL {
            builder.read_table(table, &read(table.file_name())).unwrap();
        }
        let snapshot = builder.finish().unwrap();
        let files = &["src/lib.rs"];
        let summary = snapshot
            .summary(SummaryOptions {
                modules: &[PolicyModule {
                    name: "entry",
                    declaration: "entry",
                    files,
                }],
                ..SummaryOptions::default()
            })
            .unwrap();
        let scope = summary.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
        let groups = [GroupMembership {
            name: "entry",
            files,
            complete: true,
        }];
        let policy = PolicyRule {
            policy_id: "fixture",
            name: "fixture",
            kind: PolicyRuleKind::AllowedDependencies,
            status: PolicyStatus::Violation,
            held: false,
            groups: &groups,
            unassigned_files: &[],
            declarations: &[],
            observations: &[],
            violations: &[],
        };
        let open = [MapItemId::Directory("src")];
        let directory = MapKey::Directory { path: "src".into() };
        let module = MapKey::PolicyModule {
            name: "entry".into(),
        };
        for expanded in [&[][..], &open[..], &[][..]] {
            let query = MapQuery {
                grouping: MapGrouping::PolicyModules,
                expanded,
                ..MapQuery::default()
            };
            let mut ordinary =
                scene(&summary, &scope, query, ReferenceFilter::All, None, false).unwrap();
            apply_policy(&summary, ReferenceFilter::All, policy, &mut ordinary).unwrap();
            let MapReply::Scene {
                cards,
                card_details,
                directions,
                ..
            } = ordinary
            else {
                panic!("the query must return a scene")
            };
            assert_eq!(cards.len(), card_details.len());
            let frames = cards
                .iter()
                .zip(&card_details)
                .filter(|(card, _)| matches!(card, super::MapCard { key, .. } if *key == directory))
                .collect::<Vec<_>>();
            let [(frame, detail)] = frames.as_slice() else {
                panic!("the policy and native directory must share a frame")
            };
            assert!(frame.expanded, "the policy module stays inside the frame");
            assert!(cards.iter().any(|card| matches!(card, super::MapCard { key, parent, .. } if *key == module && parent.as_ref() == Some(&directory))));
            if expanded.is_empty() {
                assert!(matches!(
                    detail.policy_frame,
                    Some(MapPolicyFrame::Collapsed)
                ));
                assert!(directions.iter().any(|row| {
                    let super::MapDirectionRow { key, .. } = row;
                    key.from == module && key.to == directory
                }));
            } else {
                assert!(matches!(
                    detail.policy_frame,
                    Some(MapPolicyFrame::Expanded)
                ));
                assert!(cards.iter().any(|card| matches!(card, super::MapCard { key: MapKey::File { path }, parent, .. } if path == "src/views.rs" && parent.as_ref() == Some(&directory))));
            }
        }
    }
}
