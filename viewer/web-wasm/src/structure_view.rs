use std::collections::BTreeSet;
use std::sync::Arc;

use gosanja_schema::position::Site;
use gosanja_schema::snapshot::RefRole;
use gosanja_viewer_model::structure::{
    CallFacts, CallFactsStatus, DefinitionLocation, DefinitionNeighbor, Edge, EdgeReferenceSite,
    Endpoint, ExternalRelation, GroupingAnchor, GroupingSuggestion, ModuleRule, NeighborEvidence,
    NodeId, NodeInfo, NodeKind, OwnedStructure, ReferenceKind, ReferenceKindCount,
    RelationDirectionCounts, RelationFactCounts, Scope, ScopeDependency, SelectionCount, SiteBasis,
    StructureError, StructureModel, StructureOptions, StructureQuery, TestView, Totals,
    UnmappedRelationDirections, UnplacedRelationFacts, View,
};
use gosanja_viewer_model::{Direction, PageRequest, SnapshotModel};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

use crate::dto::{CoverageInfo, DisplayMessage, Location, LocationKind, Problem, word};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum StructureScope {
    Directory { path: String },
    Group { owner: String },
}

impl StructureScope {
    fn matches(&self, node: NodeInfo<'_>) -> bool {
        match self {
            Self::Directory { path } => node.kind == NodeKind::Directory && node.path == path,
            Self::Group { owner } => node.kind == NodeKind::Group && node.cluster == owner,
        }
    }
}

#[derive(Debug, Deserialize, Tsify)]
pub struct StructureRequest {
    pub scope: StructureScope,
    pub hint: Option<usize>,
    pub groups: Vec<String>,
    pub hide_tests: bool,
    pub action: StructureAction,
}

#[derive(Debug, Deserialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum StructureAction {
    View,
    Sites {
        edge: usize,
        from: usize,
        to: usize,
        offset: usize,
        #[serde(default)]
        role: Option<StructureRole>,
    },
    Dependencies {
        offset: usize,
    },
    ExternalRelations {
        offset: usize,
    },
    Suggestions {
        offset: usize,
    },
    Neighbors {
        key: String,
        incoming: bool,
        offset: usize,
    },
    NeighborSites {
        key: String,
        neighbor: String,
        incoming: bool,
        offset: usize,
    },
}

#[derive(Debug, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum StructureReply {
    View {
        view: Box<StructureMapView>,
    },
    Sites {
        items: Vec<StructureSite>,
        counts: StructureCount,
        unmatched_by_role: usize,
        next: Option<usize>,
    },
    Dependencies {
        items: Vec<StructureDefinition>,
        unknown: StructureCount,
        next: Option<usize>,
    },
    ExternalRelations {
        items: Vec<StructureExternalRelation>,
        facts: StructureRelationFactCounts,
        next: Option<usize>,
    },
    Suggestions {
        items: Vec<StructureSuggestion>,
        withheld: usize,
        next: Option<usize>,
    },
    Neighbors {
        items: Vec<StructureDefinition>,
        next: Option<usize>,
    },
    NeighborSites {
        items: Vec<StructureNeighborSite>,
        next: Option<usize>,
    },
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureMapView {
    pub scope: StructureNode,
    pub breadcrumbs: Vec<StructureNode>,
    pub nodes: Vec<StructureCard>,
    pub edges: Vec<StructureEdge>,
    pub outside: Vec<StructureNode>,
    pub counts: StructureTotals,
    pub coverage: CoverageInfo,
    pub external: StructureCount,
    pub unassigned: StructureCount,
    pub call_facts: StructureCallFacts,
    pub unmapped_relation_directions: StructureUnmappedRelationDirections,
    pub external_relation_facts: StructureRelationFactCounts,
    pub unplaced_relation_facts: StructureUnplacedRelationFacts,
    pub internal_relation_facts: StructureRelationFactCounts,
    pub missing_groups: Vec<String>,
    pub scope_unavailable: bool,
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureNode {
    pub id: usize,
    pub scope: Option<StructureScope>,
    pub name: String,
    pub path: String,
}

impl From<NodeInfo<'_>> for StructureNode {
    fn from(node: NodeInfo<'_>) -> Self {
        let (path, name) = if node.parent.is_some() {
            (node.path, node.name)
        } else {
            ("", "")
        };
        let scope = match node.kind {
            NodeKind::Directory => Some(StructureScope::Directory { path: path.into() }),
            NodeKind::Group => Some(StructureScope::Group {
                owner: node.cluster.into(),
            }),
            NodeKind::File => None,
        };
        Self {
            id: node.id.0,
            scope,
            name: name.into(),
            path: path.into(),
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureCard {
    pub node: StructureNode,
    pub rank: usize,
    pub ordinal: usize,
    pub component: usize,
    pub counts: StructureTotals,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum StructureRole {
    Roleless,
    Import,
    Write,
    Read,
    Render,
    Generated,
    Test,
    ForwardDefinition,
    Unknown,
}

impl From<RefRole> for StructureRole {
    fn from(role: RefRole) -> Self {
        match role {
            RefRole::Import => Self::Import,
            RefRole::Write => Self::Write,
            RefRole::Read => Self::Read,
            RefRole::Render => Self::Render,
            RefRole::Generated => Self::Generated,
            RefRole::Test => Self::Test,
            RefRole::ForwardDefinition => Self::ForwardDefinition,
            RefRole::Unknown => Self::Unknown,
        }
    }
}

impl StructureRole {
    fn matches(self, roles: Option<&[RefRole]>) -> bool {
        let roles = roles.unwrap_or_default();
        if self == Self::Roleless {
            roles.is_empty()
        } else {
            roles.iter().any(|&role| Self::from(role) == self)
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureRoleCount {
    pub role: StructureRole,
    pub counts: StructureCount,
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureProvenanceCount {
    pub provenance: String,
    pub counts: StructureCount,
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureEdge {
    pub id: usize,
    pub from: usize,
    pub to: usize,
    pub incoming: bool,
    pub outgoing: bool,
    pub counts: StructureCount,
    /// This breakdown partitions `counts` and counts reference sites.
    pub reference_kinds: Vec<StructureReferenceKindCount>,
    /// Counts recorded rows independently from reference sites.
    pub independent_facts: StructureRelationFactCounts,
    /// A reference site can contribute to more than one recorded role.
    pub role_counts: Vec<StructureRoleCount>,
    /// Uses the reference row's recorded provenance.
    pub provenance_counts: Vec<StructureProvenanceCount>,
}

#[derive(Debug, Serialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum StructureReferenceKind {
    Type,
    Constant,
    Other,
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureReferenceKindCount {
    pub kind: StructureReferenceKind,
    pub counts: StructureCount,
    pub recorded_kinds: Vec<String>,
}

impl From<&ReferenceKindCount<'_>> for StructureReferenceKindCount {
    fn from(value: &ReferenceKindCount<'_>) -> Self {
        let kind = match value.kind {
            ReferenceKind::Type => StructureReferenceKind::Type,
            ReferenceKind::Constant => StructureReferenceKind::Constant,
            ReferenceKind::Other => StructureReferenceKind::Other,
        };
        Self {
            kind,
            counts: value.counts.into(),
            recorded_kinds: value
                .recorded_kinds
                .iter()
                .map(|&name| name.into())
                .collect(),
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum StructureCallFactsStatus {
    Complete,
    Partial,
    Absent,
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureCallLayer {
    pub scope: String,
    pub layer: String,
    pub state: String,
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureCallFacts {
    pub status: StructureCallFactsStatus,
    pub layers: Vec<StructureCallLayer>,
    pub limitations: usize,
    pub observed_call_rows: bool,
}

impl From<&CallFacts<'_>> for StructureCallFacts {
    fn from(facts: &CallFacts<'_>) -> Self {
        let status = match facts.status {
            CallFactsStatus::Complete => StructureCallFactsStatus::Complete,
            CallFactsStatus::Partial => StructureCallFactsStatus::Partial,
            CallFactsStatus::Absent => StructureCallFactsStatus::Absent,
        };
        let layers = facts
            .layers
            .iter()
            .map(|layer| StructureCallLayer {
                scope: layer.scope.into(),
                layer: word(layer.layer),
                state: word(layer.state),
            })
            .collect();
        Self {
            status,
            layers,
            limitations: facts.limitations,
            observed_call_rows: facts.observed_call_rows,
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureRelationFactCounts {
    pub calls: StructureCount,
    pub implements: StructureCount,
}

impl From<RelationFactCounts> for StructureRelationFactCounts {
    fn from(facts: RelationFactCounts) -> Self {
        Self {
            calls: facts.calls.into(),
            implements: facts.implements.into(),
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureUnmappedRelationDirections {
    pub without_references: StructureRelationDirectionCounts,
    pub reference_edge_hidden: StructureRelationDirectionCounts,
}

impl From<UnmappedRelationDirections> for StructureUnmappedRelationDirections {
    fn from(value: UnmappedRelationDirections) -> Self {
        Self {
            without_references: value.without_references.into(),
            reference_edge_hidden: value.reference_edge_hidden.into(),
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureRelationDirectionCounts {
    pub directions: StructureCount,
    pub calls: StructureCount,
    pub implements: StructureCount,
}

impl From<RelationDirectionCounts> for StructureRelationDirectionCounts {
    fn from(value: RelationDirectionCounts) -> Self {
        Self {
            directions: value.directions.into(),
            calls: value.facts.calls.into(),
            implements: value.facts.implements.into(),
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureUnplacedRelationFacts {
    pub source: StructureRelationFactCounts,
    pub target: StructureRelationFactCounts,
    pub root: StructureRelationFactCounts,
}

impl From<UnplacedRelationFacts> for StructureUnplacedRelationFacts {
    fn from(facts: UnplacedRelationFacts) -> Self {
        Self {
            source: facts.source.into(),
            target: facts.target.into(),
            root: facts.root.into(),
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureExternalPackage {
    pub manager: String,
    pub name: String,
    pub version: String,
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureExternalRelation {
    pub key: String,
    pub symbol: String,
    pub package: StructureExternalPackage,
    pub facts: StructureRelationFactCounts,
}

impl From<ExternalRelation<'_>> for StructureExternalRelation {
    fn from(entry: ExternalRelation<'_>) -> Self {
        Self {
            key: entry.key.into(),
            symbol: entry.symbol.into(),
            package: StructureExternalPackage {
                manager: entry.package.manager.clone(),
                name: entry.package.name.clone(),
                version: entry.package.version.clone(),
            },
            facts: entry.facts.into(),
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureTotals {
    pub files: StructureCount,
    pub internal: StructureCount,
    pub incoming: StructureCount,
    pub outgoing: StructureCount,
}

impl From<Totals> for StructureTotals {
    fn from(totals: Totals) -> Self {
        Self {
            files: totals.files.into(),
            internal: totals.internal.into(),
            incoming: totals.incoming.into(),
            outgoing: totals.outgoing.into(),
        }
    }
}

#[derive(Debug, PartialEq, Eq, Serialize, Tsify)]
pub struct StructureCount {
    pub shown: usize,
    pub hidden: usize,
}

impl From<SelectionCount> for StructureCount {
    fn from(count: SelectionCount) -> Self {
        Self {
            shown: count.shown,
            hidden: count.hidden,
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureSite {
    pub location: Location,
    pub target: Option<Location>,
    pub from: String,
    pub to: String,
    pub roles: Option<Vec<StructureRole>>,
    pub provenance: String,
}

impl From<EdgeReferenceSite<'_>> for StructureSite {
    fn from(item: EdgeReferenceSite<'_>) -> Self {
        Self {
            location: site_location(item.site.site),
            target: item.site.target.map(definition_location),
            from: item.from.into(),
            to: item.to.into(),
            roles: item
                .roles
                .map(|roles| roles.iter().copied().map(Into::into).collect()),
            provenance: item.provenance.into(),
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureNeighborSite {
    pub location: Option<Location>,
    pub from: String,
    pub to: String,
    pub provenance: String,
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureDefinition {
    pub key: String,
    pub name: String,
    pub location: Option<Location>,
    pub sites: StructureCount,
    pub relations: Option<StructureCount>,
}

impl From<ScopeDependency<'_>> for StructureDefinition {
    fn from(item: ScopeDependency<'_>) -> Self {
        Self {
            key: item.key.into(),
            name: item.name.into(),
            location: Some(definition_location(item.location)),
            sites: item.references.into(),
            relations: None,
        }
    }
}

impl From<DefinitionNeighbor<'_>> for StructureDefinition {
    fn from(item: DefinitionNeighbor<'_>) -> Self {
        Self {
            key: item.key.into(),
            name: item.name.into(),
            location: item.location.map(definition_location),
            sites: item.sites.into(),
            relations: Some(item.relations.into()),
        }
    }
}

impl From<NeighborEvidence<'_>> for StructureNeighborSite {
    fn from(item: NeighborEvidence<'_>) -> Self {
        Self {
            location: item.site.map(site_location),
            from: item.from.into(),
            to: item.to.into(),
            provenance: item.provenance.into(),
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureSuggestion {
    pub owner: StructureAnchor,
    pub members: Vec<StructureAnchor>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct StructureAnchor {
    pub name: String,
    pub location: Location,
}

impl From<GroupingAnchor<'_>> for StructureAnchor {
    fn from(anchor: GroupingAnchor<'_>) -> Self {
        Self {
            name: anchor.name.into(),
            location: definition_location(anchor.definition),
        }
    }
}

impl From<GroupingSuggestion<'_>> for StructureSuggestion {
    fn from(suggestion: GroupingSuggestion<'_>) -> Self {
        Self {
            owner: suggestion.owner.into(),
            members: suggestion.members.into_iter().map(Into::into).collect(),
        }
    }
}

fn definition_location(definition: DefinitionLocation<'_>) -> Location {
    Location::range(definition.file, definition.range).with_kind(LocationKind::Definition)
}

fn site_location(site: &Site) -> Location {
    Location::range(site.file(), site.range()).with_kind(LocationKind::Reference)
}

fn page(offset: usize) -> PageRequest {
    PageRequest { offset, limit: 50 }
}

fn project_sites(
    view: &View<'_>,
    edge: &Edge<'_>,
    offset: usize,
    role: Option<StructureRole>,
) -> Result<StructureReply, StructureError> {
    let request = page(offset);
    let (sites, shown, next) = if let Some(role) = role {
        let shown = edge
            .role_counts()
            .iter()
            .find(|entry| entry.role.map_or(StructureRole::Roleless, Into::into) == role)
            .map_or(0, |entry| entry.references.shown);
        let mut sites = Vec::new();
        let mut raw = (offset < shown).then_some(0);
        let mut skip = offset;
        while let Some(raw_offset) = raw {
            let batch = view.edge_reference_sites(
                edge.id,
                PageRequest {
                    offset: raw_offset,
                    limit: 200,
                },
            )?;
            for site in batch
                .items
                .into_iter()
                .filter(|item| role.matches(item.roles))
            {
                if skip > 0 {
                    skip -= 1;
                } else {
                    sites.push(site);
                    if sites.len() == request.limit {
                        break;
                    }
                }
            }
            raw = batch.next_offset.filter(|_| sites.len() < request.limit);
        }
        let end = offset + sites.len();
        (sites, shown, (end < shown).then_some(end))
    } else {
        let result = view.edge_reference_sites(edge.id, request)?;
        (result.items, result.counts.shown, result.next_offset)
    };
    Ok(StructureReply::Sites {
        items: sites.into_iter().map(Into::into).collect(),
        counts: StructureCount {
            shown,
            hidden: edge.references.hidden,
        },
        unmatched_by_role: edge.references.shown - shown,
        next,
    })
}

fn endpoint_id(endpoint: Endpoint) -> usize {
    match endpoint {
        Endpoint::Child(id) | Endpoint::Outside(id) => id.0,
    }
}

fn map_view(
    graph: &StructureModel<'_>,
    view: &View<'_>,
    missing_groups: Vec<String>,
    scope_unavailable: bool,
) -> StructureMapView {
    let mut breadcrumbs = Vec::new();
    let mut cursor = view.scope.parent;
    while let Some(parent) = cursor.and_then(|id| graph.node(id)) {
        breadcrumbs.push(parent.into());
        cursor = parent.parent;
    }
    breadcrumbs.reverse();
    let mut outside = BTreeSet::new();
    let edges = view
        .edges()
        .iter()
        .map(|edge| {
            let incoming = matches!(edge.from, Endpoint::Outside(_));
            let outgoing = matches!(edge.to, Endpoint::Outside(_));
            let from = endpoint_id(edge.from);
            let to = endpoint_id(edge.to);
            if incoming {
                outside.insert(from);
            }
            if outgoing {
                outside.insert(to);
            }
            StructureEdge {
                id: edge.id,
                from,
                to,
                incoming,
                outgoing,
                counts: edge.references.into(),
                reference_kinds: edge.reference_kinds().iter().map(Into::into).collect(),
                independent_facts: edge.independent_facts.into(),
                role_counts: edge
                    .role_counts()
                    .iter()
                    .map(|entry| StructureRoleCount {
                        role: entry.role.map_or(StructureRole::Roleless, Into::into),
                        counts: entry.references.into(),
                    })
                    .collect(),
                provenance_counts: edge
                    .provenance_counts()
                    .iter()
                    .map(|entry| StructureProvenanceCount {
                        provenance: entry.provenance.into(),
                        counts: entry.references.into(),
                    })
                    .collect(),
            }
        })
        .collect();
    StructureMapView {
        scope: view.scope.into(),
        breadcrumbs,
        nodes: view
            .nodes()
            .iter()
            .map(|item| StructureCard {
                node: item.info.into(),
                rank: item.order.layer,
                ordinal: item.order.ordinal,
                component: item.order.component,
                counts: item.totals.into(),
            })
            .collect(),
        edges,
        outside: outside
            .into_iter()
            .filter_map(|id| graph.node(NodeId(id)))
            .map(Into::into)
            .collect(),
        counts: view.totals.into(),
        coverage: view.coverage.snapshot.clone().into(),
        external: view.coverage.scope_external.into(),
        unassigned: view.coverage.scope_unassigned.into(),
        call_facts: (&view.call_facts).into(),
        unmapped_relation_directions: view.unmapped_relation_directions.into(),
        external_relation_facts: view.external_relation_facts.into(),
        unplaced_relation_facts: view.unplaced_relation_facts.into(),
        internal_relation_facts: view.internal_relation_facts.into(),
        missing_groups,
        scope_unavailable,
    }
}

fn resolve_scope(
    graph: &StructureModel<'_>,
    wanted: &StructureScope,
    hint: Option<usize>,
) -> Result<Scope, StructureError> {
    let path = match wanted {
        StructureScope::Directory { path } if path.is_empty() => return Ok(Scope::Root),
        StructureScope::Directory { path } | StructureScope::Group { owner: path } => path,
    };
    if let Some(node) = hint.and_then(|id| graph.node(NodeId(id)))
        && wanted.matches(node)
    {
        return Ok(Scope::Node(node.id));
    }
    let mut scope = Scope::Root;
    loop {
        let view = graph.view(StructureQuery {
            scope,
            tests: TestView::Include,
        })?;
        if let Some(node) = view.nodes().iter().find(|node| wanted.matches(node.info)) {
            return Ok(Scope::Node(node.info.id));
        }
        let next = view.nodes().iter().find(|node| {
            node.info.kind == NodeKind::Directory
                && path
                    .strip_prefix(node.info.path)
                    .is_some_and(|rest| rest.starts_with('/'))
        });
        scope = Scope::Node(next.ok_or(StructureError::UnknownScope)?.info.id);
    }
}

fn group_rules(
    snapshot: &SnapshotModel,
    groups: &[String],
) -> Result<(Vec<ModuleRule>, Vec<String>), StructureError> {
    let mut owners: BTreeSet<&str> = groups.iter().map(String::as_str).collect();
    let mut rules = Vec::new();
    let mut next = Some(0);
    while let Some(offset) = next.filter(|_| !owners.is_empty()) {
        let suggestions = snapshot.grouping_suggestions(page(offset))?;
        next = suggestions.next_offset;
        for suggestion in suggestions.items {
            let owner = suggestion.owner;
            if !owners.remove(owner.definition.file) {
                continue;
            }
            rules.extend(
                std::iter::once(owner)
                    .chain(suggestion.members)
                    .map(|anchor| ModuleRule {
                        path: anchor.definition.file.into(),
                        prefix: false,
                        module: owner.name.into(),
                        cluster: owner.definition.file.into(),
                    }),
            );
        }
    }
    Ok((rules, owners.into_iter().map(str::to_owned).collect()))
}

fn direction(incoming: bool) -> Direction {
    if incoming {
        Direction::Incoming
    } else {
        Direction::Outgoing
    }
}

#[derive(Debug)]
pub(crate) struct StructureCache {
    groups: Vec<String>,
    graph: OwnedStructure,
    missing_groups: Vec<String>,
}

pub(crate) fn project(
    snapshot: &Arc<SnapshotModel>,
    cache: &mut Option<StructureCache>,
    request: StructureRequest,
) -> Result<StructureReply, Problem> {
    project_structure(snapshot, cache, request).map_err(|error| {
        Problem::new("structure", DisplayMessage::InvalidRequest).with_diagnostic(error.to_string())
    })
}

fn project_structure(
    snapshot: &Arc<SnapshotModel>,
    cache: &mut Option<StructureCache>,
    mut request: StructureRequest,
) -> Result<StructureReply, StructureError> {
    if let StructureAction::Suggestions { offset } = request.action {
        let result = snapshot.grouping_suggestions(page(offset))?;
        return Ok(StructureReply::Suggestions {
            items: result.items.into_iter().map(Into::into).collect(),
            withheld: result.withheld_for_overlap,
            next: result.next_offset,
        });
    }
    request.groups.sort_unstable();
    request.groups.dedup();
    if cache
        .as_ref()
        .is_none_or(|cached| cached.groups != request.groups)
    {
        let (modules, missing_groups) = group_rules(snapshot, &request.groups)?;
        *cache = None;
        let graph = OwnedStructure::new(
            Arc::clone(snapshot),
            &StructureOptions {
                sites: SiteBasis::All,
                modules,
                ..StructureOptions::default()
            },
        )?;
        *cache = Some(StructureCache {
            groups: std::mem::take(&mut request.groups),
            graph,
            missing_groups,
        });
    }
    let cached = cache
        .as_ref()
        .expect("projection is initialized for these groups");
    project_scope(&cached.graph.model(), &cached.missing_groups, request)
}

fn project_scope(
    graph: &StructureModel<'_>,
    missing_groups: &[String],
    request: StructureRequest,
) -> Result<StructureReply, StructureError> {
    let tests = if request.hide_tests {
        TestView::HideTests
    } else {
        TestView::Include
    };
    let scope = || resolve_scope(graph, &request.scope, request.hint);
    let query = |scope| StructureQuery { scope, tests };
    match request.action {
        StructureAction::View => {
            let scope = scope();
            let unavailable = scope.is_err();
            let view = graph.view(query(scope.unwrap_or(Scope::Root)))?;
            Ok(StructureReply::View {
                view: Box::new(map_view(graph, &view, missing_groups.to_vec(), unavailable)),
            })
        }
        StructureAction::Sites {
            edge,
            from,
            to,
            offset,
            role,
        } => {
            let view = graph.view(query(scope()?))?;
            let edge = view
                .edges()
                .get(edge)
                .filter(|edge| endpoint_id(edge.from) == from && endpoint_id(edge.to) == to)
                .ok_or(StructureError::UnknownEdge)?;
            project_sites(&view, edge, offset, role)
        }
        StructureAction::Dependencies { offset } => {
            let result = graph.scope_dependencies(query(scope()?), page(offset))?;
            Ok(StructureReply::Dependencies {
                items: result.items.into_iter().map(Into::into).collect(),
                unknown: result.without_definition.into(),
                next: result.next_offset,
            })
        }
        StructureAction::ExternalRelations { offset } => {
            let result = graph.external_relations(query(scope()?), page(offset))?;
            Ok(StructureReply::ExternalRelations {
                items: result.items.into_iter().map(Into::into).collect(),
                facts: result.facts.into(),
                next: result.next_offset,
            })
        }
        StructureAction::Neighbors {
            key,
            incoming,
            offset,
        } => {
            let result = graph
                .definition_neighbors(&key, direction(incoming), tests)?
                .page(page(offset))?;
            Ok(StructureReply::Neighbors {
                items: result.items.into_iter().map(Into::into).collect(),
                next: result.next_offset,
            })
        }
        StructureAction::NeighborSites {
            key,
            neighbor,
            incoming,
            offset,
        } => {
            let result = graph
                .definition_neighbors(&key, direction(incoming), tests)?
                .evidence(&neighbor, page(offset))?;
            Ok(StructureReply::NeighborSites {
                items: result.items.into_iter().map(Into::into).collect(),
                next: result.next_offset,
            })
        }
        StructureAction::Suggestions { .. } => unreachable!("handled before file projection"),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gosanja_viewer_model::{Limits, SnapshotBuilder, Table};

    use super::*;

    fn fixture_path(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(name)
            .join("expected")
    }

    fn fixture(name: &str) -> Arc<SnapshotModel> {
        read_fixture(&fixture_path(name), None)
    }

    fn read_fixture(path: &Path, relations: Option<&[u8]>) -> Arc<SnapshotModel> {
        let read = |name| std::fs::read(path.join(name)).unwrap();
        let mut builder =
            SnapshotBuilder::begin(&read("manifest.json"), Limits::default()).unwrap();
        for table in Table::ALL {
            if let (Table::Relations, Some(relations)) = (table, relations) {
                builder.read_table(table, relations).unwrap();
                continue;
            }
            builder.read_table(table, &read(table.file_name())).unwrap();
        }
        Arc::new(builder.finish().unwrap())
    }

    #[test]
    fn edge_sites_use_all_positions_and_reject_a_stale_direction() {
        let model = fixture("rust-basic");
        let mut cache = None;
        let request = |action| StructureRequest {
            scope: StructureScope::Directory { path: "src".into() },
            hint: Some(0),
            groups: vec![],
            hide_tests: false,
            action,
        };
        let StructureReply::View { view } =
            project_structure(&model, &mut cache, request(StructureAction::View)).unwrap()
        else {
            panic!("expected a structure view");
        };
        assert_eq!(view.scope.path, "src");
        let [edge] = view.edges.as_slice() else {
            panic!("expected the lib.rs to views.rs edge");
        };
        assert_eq!(edge.counts.shown, 3);
        let sites = |from, to| StructureAction::Sites {
            edge: edge.id,
            from,
            to,
            offset: 0,
            role: None,
        };
        let StructureReply::Sites { items, .. } =
            project_structure(&model, &mut cache, request(sites(edge.from, edge.to))).unwrap()
        else {
            panic!("expected reference sites");
        };
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].location.file, "src/lib.rs");
        assert_eq!(items[0].location.line, 2);
        assert_eq!(items[0].location.column, Some(8));
        assert_eq!(items[0].target.as_ref().unwrap().file, "src/views.rs");
        assert_eq!(items[0].from, "cargo:demo:crate/");
        assert_eq!(items[0].to, "cargo:demo:views/");
        assert_eq!(items[0].roles.as_deref(), Some([].as_slice()));
        assert_eq!(items[0].provenance, "core:reference-in-body");
        for (from, to) in [
            (edge.to, edge.from),
            (edge.from, edge.from),
            (edge.to, edge.to),
        ] {
            assert!(matches!(
                project_structure(&model, &mut cache, request(sites(from, to))),
                Err(StructureError::UnknownEdge)
            ));
        }
    }

    #[test]
    fn a_site_role_filters_the_complete_edge_before_pagination() {
        let model = fixture("go-flow");
        let mut cache = None;
        let request = |action| StructureRequest {
            scope: StructureScope::Directory {
                path: "meter".into(),
            },
            hint: None,
            groups: vec![],
            hide_tests: true,
            action,
        };
        let StructureReply::View { view } =
            project_structure(&model, &mut cache, request(StructureAction::View)).unwrap()
        else {
            panic!("expected a structure view");
        };
        let edge = &view.edges[0];
        let cases = [
            StructureRole::Read,
            StructureRole::Roleless,
            StructureRole::Render,
        ];
        for role in cases {
            let StructureReply::Sites {
                items,
                counts,
                unmatched_by_role,
                next,
            } = project_structure(
                &model,
                &mut cache,
                request(StructureAction::Sites {
                    edge: edge.id,
                    from: edge.from,
                    to: edge.to,
                    offset: 0,
                    role: Some(role),
                }),
            )
            .unwrap()
            else {
                panic!("expected reference sites");
            };
            let expected = edge
                .role_counts
                .iter()
                .find(|entry| entry.role == role)
                .map_or(0, |entry| entry.counts.shown);
            assert_eq!(items.len(), expected);
            assert_eq!(counts.shown, expected);
            assert_eq!(counts.hidden, edge.counts.hidden);
            assert_eq!(unmatched_by_role, edge.counts.shown - expected);
            assert!(next.is_none());
            for item in items {
                let roles = item.roles.unwrap_or_default();
                if role == StructureRole::Roleless {
                    assert_eq!(roles, []);
                } else {
                    assert!(roles.contains(&role));
                }
                assert_eq!(item.provenance, "core:reference-in-body");
            }
        }
    }

    #[test]
    fn a_role_page_can_start_after_one_full_batch_of_other_roles() {
        use serde_json::{Value, json};

        let path = fixture_path("rust-basic");
        let rows = std::fs::read_to_string(path.join("relations.jsonl")).unwrap();
        let mut relations = String::new();
        for line in rows.lines() {
            let mut row: Value = serde_json::from_str(line).unwrap();
            if row["rel"] == "ref" && row["from"] == "cargo:demo:crate/" {
                let site = row["sites"][0].clone();
                match row["to"].as_str() {
                    Some("cargo:demo:views/") => row["sites"] = json!(vec![site; 205]),
                    Some("cargo:demo:views/render().") => {
                        row["roles"] = json!(["read", "write"]);
                        row["sites"] = json!(vec![site; 205]);
                    }
                    _ => {}
                }
            }
            relations.push_str(&row.to_string());
            relations.push('\n');
        }
        let snapshot = read_fixture(&path, Some(relations.as_bytes()));
        let graph = snapshot
            .structure(&StructureOptions {
                sites: SiteBasis::All,
                ..StructureOptions::default()
            })
            .unwrap();
        let scope = resolve_scope(
            &graph,
            &StructureScope::Directory { path: "src".into() },
            None,
        )
        .unwrap();
        let view = graph
            .view(StructureQuery {
                scope,
                tests: TestView::Include,
            })
            .unwrap();
        let edge = &view.edges()[0];
        for (offset, size, expected_next) in [
            (0, 50, Some(50)),
            (200, 5, None),
            (205, 0, None),
            (210, 0, None),
        ] {
            let StructureReply::Sites {
                items,
                counts,
                unmatched_by_role,
                next,
            } = project_sites(&view, edge, offset, Some(StructureRole::Read)).unwrap()
            else {
                panic!("expected reference sites");
            };
            assert_eq!(items.len(), size);
            assert_eq!(counts.shown, 205);
            assert_eq!(unmatched_by_role, 205);
            assert_eq!(next, expected_next);
            assert!(
                items
                    .iter()
                    .all(|item| item.to == "cargo:demo:views/render().")
            );
        }
    }

    #[test]
    #[ignore = "requires the real structure snapshot/source pair"]
    fn live_role_evidence_agrees_with_the_model_rust() {
        assert_live_role_evidence(
            "rust",
            "crates/core/src",
            "crates/core/src/validate.rs",
            "crates/core/src/validate",
        );
    }

    #[test]
    #[ignore = "requires the real structure snapshot/source pair"]
    fn live_role_evidence_agrees_with_the_model_typescript() {
        assert_live_role_evidence(
            "typescript",
            "packages",
            "packages/eslint-plugin",
            "packages/utils",
        );
    }

    fn assert_live_role_evidence(name: &str, path: &str, source: &str, destination: &str) {
        let corpus = std::env::var_os("GOSANJA_STRUCTURE_CORPUS").unwrap();
        let snapshot = read_fixture(&Path::new(&corpus).join(name).join("snapshot"), None);
        let graph = snapshot
            .structure(&StructureOptions {
                sites: SiteBasis::All,
                ..StructureOptions::default()
            })
            .unwrap();
        let scope = resolve_scope(
            &graph,
            &StructureScope::Directory { path: path.into() },
            None,
        )
        .unwrap();
        for tests in [TestView::Include, TestView::HideTests] {
            let view = graph.view(StructureQuery { scope, tests }).unwrap();
            let path_of = |endpoint| graph.node(NodeId(endpoint_id(endpoint))).unwrap().path;
            let edge = view
                .edges()
                .iter()
                .find(|edge| path_of(edge.from) == source && path_of(edge.to) == destination)
                .unwrap();
            let projected = map_view(&graph, &view, Vec::new(), false);
            let projected = &projected.edges[edge.id];
            assert_eq!(projected.counts, edge.references.into());
            assert_eq!(projected.role_counts.len(), edge.role_counts().len());
            assert_eq!(
                projected.provenance_counts.len(),
                edge.provenance_counts().len()
            );
            for (dto, raw) in projected.role_counts.iter().zip(edge.role_counts()) {
                assert_eq!(
                    dto.role,
                    raw.role.map_or(StructureRole::Roleless, Into::into)
                );
                assert_eq!(dto.counts, raw.references.into());
            }
            for (dto, raw) in projected
                .provenance_counts
                .iter()
                .zip(edge.provenance_counts())
            {
                assert_eq!(dto.provenance, raw.provenance);
                assert_eq!(dto.counts, raw.references.into());
            }
            let role = edge
                .role_counts()
                .iter()
                .filter(|row| row.references.shown > 0)
                .min_by_key(|row| row.references.shown)
                .unwrap();
            let expected = (0..edge.references.shown)
                .step_by(200)
                .flat_map(|offset| {
                    view.edge_reference_sites(edge.id, PageRequest { offset, limit: 200 })
                        .unwrap()
                        .items
                })
                .filter(|item| {
                    role.role
                        .map_or(item.roles.is_none_or(<[_]>::is_empty), |role| {
                            item.roles.is_some_and(|roles| roles.contains(&role))
                        })
                })
                .collect::<Vec<_>>();
            let offset = (expected.len() - 1) / 50 * 50;
            let StructureReply::Sites {
                items,
                counts,
                next,
                unmatched_by_role,
            } = project_sites(
                &view,
                edge,
                offset,
                Some(role.role.map_or(StructureRole::Roleless, Into::into)),
            )
            .unwrap()
            else {
                panic!("expected reference sites");
            };
            assert_eq!(counts.shown, expected.len());
            assert_eq!(unmatched_by_role, edge.references.shown - expected.len());
            assert_eq!(items.len(), expected.len() - offset);
            assert_eq!(next, None);
            for (item, raw) in items.iter().zip(&expected[offset..]) {
                assert_eq!(item.from, raw.from);
                assert_eq!(item.to, raw.to);
                assert_eq!(item.provenance, raw.provenance);
                assert_eq!(item.location, site_location(raw.site.site));
                assert_eq!(
                    item.roles,
                    raw.roles
                        .map(|roles| roles.iter().copied().map(Into::into).collect())
                );
            }
        }
    }

    #[test]
    fn filtered_boundary_preserves_exact_hidden_site_counts() {
        let model = fixture("go-flow");
        let StructureReply::View { view } = project_structure(
            &model,
            &mut None,
            StructureRequest {
                scope: StructureScope::Directory {
                    path: "meter".into(),
                },
                hint: None,
                groups: vec!["imaginary.go".into()],
                hide_tests: true,
                action: StructureAction::View,
            },
        )
        .unwrap() else {
            panic!("expected a structure view");
        };
        assert_eq!(view.missing_groups, ["imaginary.go"]);
        assert!(!view.scope_unavailable);
        assert_eq!(
            (view.counts.incoming.shown, view.counts.incoming.hidden),
            (21, 3)
        );
        let [edge] = view.edges.as_slice() else {
            panic!("expected only the production boundary edge");
        };
        assert!(edge.incoming);
        assert!(!edge.outgoing);
        assert_eq!(view.outside[0].id, edge.from);
        assert_eq!(view.outside[0].path, "flow.go");
        assert_eq!(view.nodes[0].node.id, edge.to);
    }

    #[test]
    fn saved_group_opens_only_for_its_recorded_members() {
        let model = fixture("rust-targets");
        let mut cache = None;
        let request = |groups| StructureRequest {
            scope: StructureScope::Group {
                owner: "src/a.rs".into(),
            },
            hint: None,
            groups,
            hide_tests: false,
            action: StructureAction::View,
        };
        let StructureReply::View { view } =
            project_structure(&model, &mut cache, request(vec!["src/a.rs".into()])).unwrap()
        else {
            panic!("expected a grouped view");
        };
        assert!(!view.scope_unavailable);
        assert_eq!(view.scope.name, "a");
        let files: BTreeSet<_> = view
            .nodes
            .iter()
            .map(|card| card.node.path.as_str())
            .collect();
        assert_eq!(files, BTreeSet::from(["src/a.rs", "src/a/child.rs"]));

        let StructureReply::View { view } =
            project_structure(&model, &mut cache, request(vec![])).unwrap()
        else {
            panic!("expected the root fallback");
        };
        assert!(view.scope_unavailable);
        assert_eq!(
            view.scope.scope,
            Some(StructureScope::Directory {
                path: String::new()
            })
        );
    }
}
