use std::collections::BTreeSet;
use std::sync::Arc;

use gosanja_schema::position::Site;
use gosanja_viewer_model::structure::{
    CallFacts, CallFactsStatus, DefinitionLocation, DefinitionNeighbor, Endpoint, ExternalRelation,
    GroupingAnchor, GroupingSuggestion, ModuleRule, NeighborEvidence, NodeId, NodeInfo, NodeKind,
    OwnedStructure, ReferenceKind, ReferenceKindCount, RelationDirectionCounts, RelationFactCounts,
    Scope, ScopeDependency, SelectionCount, SiteBasis, StructureError, StructureModel,
    StructureOptions, StructureQuery, TestView, Totals, UnmappedRelationDirections,
    UnplacedRelationFacts, View,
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

#[derive(Debug, Serialize, Tsify)]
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
        } => {
            let view = graph.view(query(scope()?))?;
            let edge = view
                .edges()
                .get(edge)
                .filter(|edge| endpoint_id(edge.from) == from && endpoint_id(edge.to) == to)
                .ok_or(StructureError::UnknownEdge)?;
            let result = view.edge_sites(edge.id, page(offset))?;
            Ok(StructureReply::Sites {
                items: result
                    .items
                    .into_iter()
                    .map(|item| StructureSite {
                        location: site_location(item.site),
                        target: item.target.map(definition_location),
                    })
                    .collect(),
                counts: result.counts.into(),
                next: result.next_offset,
            })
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

    fn fixture(name: &str) -> Arc<SnapshotModel> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(name)
            .join("expected");
        let read = |name| std::fs::read(path.join(name)).unwrap();
        let mut builder =
            SnapshotBuilder::begin(&read("manifest.json"), Limits::default()).unwrap();
        for table in Table::ALL {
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
