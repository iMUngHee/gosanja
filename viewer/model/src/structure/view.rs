use std::collections::{BTreeMap, BTreeSet};

use gosanja_schema::snapshot::{Layer, RefRole};
use gosanja_structure_graph::{Counts, LayoutEdge, NodeOrder, order};

use crate::coverage::CoverageSlice;
use crate::query::page_window;
use crate::{Coverage, CoverageStatus, PageRequest};

use super::pagination::EdgeSites;
use super::projection::FileEdge;
use super::relation_kinds::{RecordedRelationFacts, reference_counts};
use super::tree::Tree;
use super::{
    CallFacts, DefinitionLocation, ExternalRelation, ExternalRelationsPage, NodeId, NodeInfo,
    ReferenceKind, ReferenceKindCount, ReferenceSite, RelationFactCounts, StructureError,
    StructureModel, StructureQuery, TestView, UnmappedRelationDirections, UnplacedRelationFacts,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Endpoint {
    Child(NodeId),
    /// The nearest sibling branch on the path from the scope to the outside file.
    Outside(NodeId),
}

/// Counts after applying the selected test filter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SelectionCount {
    pub shown: usize,
    pub hidden: usize,
}

impl SelectionCount {
    pub(super) fn from_counts(count: Counts, tests: TestView) -> Self {
        let shown = match tests {
            TestView::Include => count.recorded,
            TestView::HideTests => count.production,
        };
        Self {
            shown,
            hidden: count.recorded - shown,
        }
    }

    pub(super) fn add(&mut self, other: Self) {
        self.shown += other.shown;
        self.hidden += other.hidden;
    }
}

/// Counts relative to the selected scope or child. Internal references contribute once.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Totals {
    pub files: SelectionCount,
    pub internal: SelectionCount,
    pub incoming: SelectionCount,
    pub outgoing: SelectionCount,
}

/// Observation limits for the snapshot and selected scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructureCoverage<'a> {
    pub snapshot: Coverage<'a>,
    /// A reference whose site or local target has no file placement, across the snapshot.
    pub unassigned: SelectionCount,
    /// A reference from a placed file to a recorded external target, across the snapshot.
    pub external: SelectionCount,
    /// Unassigned references attributed to a placed endpoint within this scope.
    /// The root includes references with neither endpoint placed.
    pub scope_unassigned: SelectionCount,
    /// References to recorded external targets whose sites lie in this scope.
    pub scope_external: SelectionCount,
}

/// A direct child of the selected directory or group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node<'a> {
    pub info: NodeInfo<'a>,
    pub totals: Totals,
    pub order: NodeOrder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge<'a> {
    /// A handle valid within the view that produced this edge.
    pub id: usize,
    pub from: Endpoint,
    pub to: Endpoint,
    pub references: SelectionCount,
    pub independent_facts: RelationFactCounts,
    sites: EdgeSites<'a>,
    roles: Vec<RoleCount>,
    provenance: Vec<ProvenanceCount<'a>>,
    reference_kinds: [ReferenceKindCount<'a>; 3],
}

impl<'a> Edge<'a> {
    /// Counts per recorded role, with a separate entry for observations without one.
    ///
    /// A site can contribute to several roles, so these counts can overlap.
    #[must_use]
    pub fn role_counts(&self) -> &[RoleCount] {
        &self.roles
    }

    /// Counts by the original relation's provenance. They sum to `references`.
    #[must_use]
    pub fn provenance_counts(&self) -> &[ProvenanceCount<'a>] {
        &self.provenance
    }

    /// Type, constant and other are disjoint and sum to `references`.
    #[must_use]
    pub fn reference_kinds(&self) -> &[ReferenceKindCount<'a>] {
        &self.reference_kinds
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoleCount {
    /// Absent when no role was recorded.
    pub role: Option<RefRole>,
    pub references: SelectionCount,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProvenanceCount<'a> {
    /// The original relation row's `src`.
    pub provenance: &'a str,
    pub references: SelectionCount,
}

/// One projected site with the original reference identity and provenance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct EdgeReferenceSite<'a> {
    pub site: ReferenceSite<'a>,
    pub from: &'a str,
    pub to: &'a str,
    pub roles: Option<&'a [RefRole]>,
    /// The original relation row's `src`.
    pub provenance: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub struct EdgePage<'a> {
    pub items: Vec<ReferenceSite<'a>>,
    pub counts: SelectionCount,
    pub next_offset: Option<usize>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct EdgeReferencePage<'a> {
    pub items: Vec<EdgeReferenceSite<'a>>,
    pub counts: SelectionCount,
    pub next_offset: Option<usize>,
}

/// Outgoing references from the scope to one placed definition outside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScopeDependency<'a> {
    pub key: &'a str,
    pub name: &'a str,
    pub location: DefinitionLocation<'a>,
    pub references: SelectionCount,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ScopeDependencyPage<'a> {
    pub items: Vec<ScopeDependency<'a>>,
    pub references: SelectionCount,
    /// Placed outgoing references whose target has no definite definition.
    pub without_definition: SelectionCount,
    pub next_offset: Option<usize>,
}

#[derive(Debug)]
pub struct View<'a> {
    pub query: StructureQuery,
    pub scope: NodeInfo<'a>,
    pub totals: Totals,
    pub coverage: StructureCoverage<'a>,
    pub call_facts: CallFacts<'a>,
    pub unmapped_relation_directions: UnmappedRelationDirections,
    pub external_relation_facts: RelationFactCounts,
    pub unplaced_relation_facts: UnplacedRelationFacts,
    pub internal_relation_facts: RelationFactCounts,
    nodes: Vec<Node<'a>>,
    edges: Vec<Edge<'a>>,
}

impl<'a> View<'a> {
    /// Direct children in canonical order. Use each child's order to lay out the map.
    #[must_use]
    pub fn nodes(&self) -> &[Node<'a>] {
        &self.nodes
    }

    #[must_use]
    pub fn edges(&self) -> &[Edge<'a>] {
        &self.edges
    }

    /// Pages each visible reference's recorded site and available target definition.
    ///
    /// Sites are sorted by file and range. Target definitions break ties, and repeated
    /// recorded observations remain separate.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown edge handle or an invalid page size.
    pub fn edge_sites(
        &self,
        edge: usize,
        request: PageRequest,
    ) -> Result<EdgePage<'a>, StructureError> {
        let (sites, counts, next_offset) = self.reference_site_page(edge, request)?;
        Ok(EdgePage {
            items: sites.iter().map(|item| item.site).collect(),
            counts,
            next_offset,
        })
    }

    /// Pages the same sites as `edge_sites` and preserves each original reference row.
    ///
    /// Original keys, recorded roles and provenance break ties between equal sites.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown edge handle or an invalid page size.
    pub fn edge_reference_sites(
        &self,
        edge: usize,
        request: PageRequest,
    ) -> Result<EdgeReferencePage<'a>, StructureError> {
        let (sites, counts, next_offset) = self.reference_site_page(edge, request)?;
        Ok(EdgeReferencePage {
            items: sites,
            counts,
            next_offset,
        })
    }

    fn reference_site_page(
        &self,
        edge: usize,
        request: PageRequest,
    ) -> Result<(Vec<EdgeReferenceSite<'a>>, SelectionCount, Option<usize>), StructureError> {
        let edge = self.edges.get(edge).ok_or(StructureError::UnknownEdge)?;
        let (range, next_offset) = page_window(edge.references.shown, request)
            .map_err(|_| StructureError::InvalidLimit)?;
        Ok((edge.sites.window(range), edge.references, next_offset))
    }
}

struct ScopeProjection<'a> {
    totals: Totals,
    children: Vec<Totals>,
    endpoints: Vec<Option<Endpoint>>,
    edges: BTreeMap<(Endpoint, Endpoint), Aggregate<'a>>,
    direction_facts: BTreeMap<(Endpoint, Endpoint), RecordedRelationFacts>,
    internal_relation_facts: RecordedRelationFacts,
}

#[derive(Default)]
struct Aggregate<'a> {
    counts: SelectionCount,
    runs: Vec<&'a FileEdge>,
    roles: BTreeMap<Option<RefRole>, SelectionCount>,
    provenance: BTreeMap<&'a str, SelectionCount>,
    types: SelectionCount,
    constants: SelectionCount,
    recorded_kinds: BTreeSet<(ReferenceKind, &'a str)>,
}

impl StructureModel<'_> {
    /// Aggregates file pairs into direct children and the nearest outside sibling branches.
    ///
    /// # Errors
    ///
    /// Returns an error for a handle that does not identify a directory or group in this model.
    pub fn view(&self, query: StructureQuery) -> Result<View<'_>, StructureError> {
        let scope = self
            .data
            .tree
            .scope(query.scope)
            .ok_or(StructureError::UnknownScope)?;
        let mut projection = ScopeProjection::new(&self.data.tree, scope, query.tests);
        projection.tally(self, query.tests);
        let mut snapshot = self.snapshot.coverage(
            &self.snapshot.all_scopes(),
            &[Layer::Base],
            CoverageSlice {
                observed: !self.data.tree.files.is_empty(),
                test_layers: if query.tests == TestView::HideTests {
                    &[Layer::Syntax, Layer::Build]
                } else {
                    &[]
                },
                ..CoverageSlice::default()
            },
        );
        if self.data.tree.files.is_empty() {
            snapshot.status = CoverageStatus::Unavailable;
        }
        let whole = self.data.projection.limits[0];
        let local = self.data.projection.limits[scope.0];
        let coverage = StructureCoverage {
            snapshot,
            unassigned: SelectionCount::from_counts(whole.unassigned, query.tests),
            external: SelectionCount::from_counts(whole.external, query.tests),
            scope_unassigned: SelectionCount::from_counts(local.unassigned, query.tests),
            scope_external: SelectionCount::from_counts(local.external, query.tests),
        };
        projection.finish(self, scope, query, coverage)
    }

    /// Lists outside definitions by outgoing reference count, then by their exact keys.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid scope or page size.
    pub fn scope_dependencies(
        &self,
        query: StructureQuery,
        request: PageRequest,
    ) -> Result<ScopeDependencyPage<'_>, StructureError> {
        let scope = self
            .data
            .tree
            .scope(query.scope)
            .ok_or(StructureError::UnknownScope)?;
        let endpoints = scope_endpoints(&self.data.tree, scope);
        let mut definitions = BTreeMap::new();
        let mut references = SelectionCount::default();
        let mut without_definition = SelectionCount::default();
        for edge in &self.data.projection.edges {
            if !matches!(
                (endpoints[edge.from.0], endpoints[edge.to.0]),
                (Some(Endpoint::Child(_)), Some(Endpoint::Outside(_)))
            ) {
                continue;
            }
            for site in &edge.sites {
                let shown = usize::from(query.tests.accepts(site.test));
                let count = SelectionCount {
                    shown,
                    hidden: 1 - shown,
                };
                let row =
                    &self.snapshot.tables.entities[self.snapshot.relations[site.row].to as usize];
                if let Some(location) = row.def.as_ref().map(DefinitionLocation::from) {
                    let entry = definitions
                        .entry(row.key.as_str())
                        .or_insert(ScopeDependency {
                            key: &row.key,
                            name: &row.name,
                            location,
                            references: SelectionCount::default(),
                        });
                    entry.references.add(count);
                    references.add(count);
                } else {
                    without_definition.add(count);
                }
            }
        }
        let mut items: Vec<_> = definitions
            .into_values()
            .filter(|item| item.references.shown > 0)
            .collect();
        items.sort_unstable_by_key(|item| (std::cmp::Reverse(item.references.shown), item.key));
        let (range, next_offset) =
            page_window(items.len(), request).map_err(|_| StructureError::InvalidLimit)?;
        Ok(ScopeDependencyPage {
            items: items[range].to_vec(),
            references,
            without_definition,
            next_offset,
        })
    }

    /// Pages external targets by shown relation rows, then by their exact key.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid scope or page size.
    pub fn external_relations(
        &self,
        query: StructureQuery,
        request: PageRequest,
    ) -> Result<ExternalRelationsPage<'_>, StructureError> {
        let tree = &self.data.tree;
        let scope = tree
            .scope(query.scope)
            .ok_or(StructureError::UnknownScope)?;
        let endpoints = scope_endpoints(tree, scope);
        let relations = &self.data.relation_facts;
        let mut targets = BTreeMap::<_, RecordedRelationFacts>::new();
        for (&(source, target), &facts) in &relations.external {
            if matches!(endpoints[source.0], Some(Endpoint::Child(_))) {
                targets.entry(target).or_default().add(facts);
            }
        }
        let mut items: Vec<_> = targets
            .into_iter()
            .filter_map(|(target, facts)| {
                let facts = facts.select(query.tests);
                let shown = facts.calls.shown + facts.implements.shown;
                let external = &self.snapshot.tables.externals[target];
                (shown != 0).then_some((
                    std::cmp::Reverse(shown),
                    ExternalRelation {
                        key: &external.key,
                        symbol: &external.symbol,
                        package: &external.package,
                        facts,
                    },
                ))
            })
            .collect();
        items.sort_unstable_by_key(|(shown, entry)| (*shown, entry.key));
        let (range, next_offset) =
            page_window(items.len(), request).map_err(|_| StructureError::InvalidLimit)?;
        Ok(ExternalRelationsPage {
            items: items[range].iter().map(|(_, entry)| *entry).collect(),
            facts: relations.external_totals[scope.0].select(query.tests),
            next_offset,
        })
    }
}

impl<'a> ScopeProjection<'a> {
    fn new(tree: &Tree, scope: NodeId, tests: TestView) -> Self {
        let files = SelectionCount::from_counts(tree.nodes[scope.0].files, tests);
        let mut projection = Self {
            totals: Totals {
                files,
                ..Totals::default()
            },
            children: vec![Totals::default(); tree.nodes.len()],
            endpoints: scope_endpoints(tree, scope),
            edges: BTreeMap::new(),
            direction_facts: BTreeMap::new(),
            internal_relation_facts: RecordedRelationFacts::default(),
        };
        for &child in &tree.nodes[scope.0].children {
            projection.children[child.0].files =
                SelectionCount::from_counts(tree.nodes[child.0].files, tests);
        }
        projection
    }

    fn tally(&mut self, model: &'a StructureModel<'_>, tests: TestView) {
        for (&(source, target), &facts) in &model.data.relation_facts.pairs {
            let from = self.endpoints[source.0].expect("every file has a scope endpoint");
            let to = self.endpoints[target.0].expect("every file has a scope endpoint");
            match (from, to) {
                (Endpoint::Outside(_), Endpoint::Outside(_)) => {}
                (Endpoint::Child(from), Endpoint::Child(to)) if from == to => {
                    self.internal_relation_facts.add(facts);
                }
                _ => self
                    .direction_facts
                    .entry((from, to))
                    .or_default()
                    .add(facts),
            }
        }
        for edge in &model.data.projection.edges {
            // Each file is under the scope or under another child of one of its ancestors.
            let from = self.endpoints[edge.from.0].expect("every file has a scope endpoint");
            let to = self.endpoints[edge.to.0].expect("every file has a scope endpoint");
            let count = SelectionCount::from_counts(edge.counts, tests);
            match (from, to) {
                (Endpoint::Outside(_), Endpoint::Outside(_)) => continue,
                (Endpoint::Child(from), Endpoint::Child(to)) => {
                    self.totals.internal.add(count);
                    if from == to {
                        self.children[from.0].internal.add(count);
                        continue;
                    }
                    self.children[from.0].outgoing.add(count);
                    self.children[to.0].incoming.add(count);
                }
                (Endpoint::Child(from), Endpoint::Outside(_)) => {
                    self.totals.outgoing.add(count);
                    self.children[from.0].outgoing.add(count);
                }
                (Endpoint::Outside(_), Endpoint::Child(to)) => {
                    self.totals.incoming.add(count);
                    self.children[to.0].incoming.add(count);
                }
            }
            let aggregate = self.edges.entry((from, to)).or_default();
            aggregate.counts.add(count);
            aggregate
                .types
                .add(SelectionCount::from_counts(edge.types, tests));
            aggregate
                .constants
                .add(SelectionCount::from_counts(edge.constants, tests));
            aggregate
                .recorded_kinds
                .extend(edge.recorded_kinds.iter().map(|&(category, target)| {
                    let name = model.snapshot.tables.entities[target]
                        .kind
                        .as_deref()
                        .expect("recorded kind representatives have a kind");
                    (category, name)
                }));
            if count.shown != 0 {
                aggregate.runs.push(edge);
            }
            for &(role, count) in &edge.roles {
                aggregate
                    .roles
                    .entry(role)
                    .or_default()
                    .add(SelectionCount::from_counts(count, tests));
            }
            for &(row, count) in &edge.provenance {
                aggregate
                    .provenance
                    .entry(&model.snapshot.relations[row].src)
                    .or_default()
                    .add(SelectionCount::from_counts(count, tests));
            }
        }
    }

    fn finish(
        mut self,
        model: &'a StructureModel<'_>,
        scope: NodeId,
        query: StructureQuery,
        coverage: StructureCoverage<'a>,
    ) -> Result<View<'a>, StructureError> {
        let snapshot = model.snapshot;
        let tree = &model.data.tree;
        let relations = &model.data.relation_facts;
        let mut layout_ids = vec![None; tree.nodes.len()];
        let mut visible = Vec::new();
        for &child in &tree.nodes[scope.0].children {
            let totals = self.children[child.0];
            if totals.files.shown > 0 {
                layout_ids[child.0] = Some(visible.len());
                // Tree::push links each child to its allocated tree entry.
                let info = tree
                    .info(child)
                    .expect("a scope's child is a recorded node");
                visible.push((info, totals));
            }
        }

        let mut layout_edges = Vec::new();
        let mut edges = Vec::new();
        let mut unmapped_relation_directions = UnmappedRelationDirections::default();
        for ((from, to), aggregate) in self.edges {
            let facts = self.direction_facts.remove(&(from, to));
            if aggregate.counts.shown == 0 {
                if let Some(facts) = facts {
                    unmapped_relation_directions
                        .reference_edge_hidden
                        .record(facts.select(query.tests));
                }
                continue;
            }
            if let (Endpoint::Child(from), Endpoint::Child(to)) = (from, to) {
                // Hiding a test file also hides its references, so shown edges have shown endpoints.
                layout_edges.push(LayoutEdge {
                    from: layout_ids[from.0].expect("a visible edge has a visible source"),
                    to: layout_ids[to.0].expect("a visible edge has a visible destination"),
                    layer_constraint: true,
                    // Layout weights are bounded independently of the exact reference counts.
                    weight: Some(u32::try_from(aggregate.counts.shown).unwrap_or(u32::MAX)),
                });
            }
            edges.push(Edge {
                id: edges.len(),
                from,
                to,
                references: aggregate.counts,
                independent_facts: facts.unwrap_or_default().select(query.tests),
                reference_kinds: reference_counts(
                    aggregate.counts,
                    aggregate.types,
                    aggregate.constants,
                    &aggregate.recorded_kinds,
                )?,
                sites: EdgeSites {
                    snapshot,
                    tests: query.tests,
                    runs: aggregate.runs,
                },
                roles: aggregate
                    .roles
                    .into_iter()
                    .map(|(role, references)| RoleCount { role, references })
                    .collect(),
                provenance: aggregate
                    .provenance
                    .into_iter()
                    .map(|(provenance, references)| ProvenanceCount {
                        provenance,
                        references,
                    })
                    .collect(),
            });
        }
        for facts in self.direction_facts.into_values() {
            unmapped_relation_directions
                .without_references
                .record(facts.select(query.tests));
        }
        let clusters: Vec<_> = visible.iter().map(|(node, _)| node.cluster).collect();
        let order = order(&clusters, &layout_edges, false);
        let nodes = visible
            .into_iter()
            .zip(order)
            .map(|((info, totals), order)| Node {
                info,
                totals,
                order,
            })
            .collect();
        Ok(View {
            query,
            // Tree::scope validates the requested handle before the view is built.
            scope: tree
                .info(scope)
                .expect("the viewed scope is a recorded node"),
            totals: self.totals,
            coverage,
            call_facts: relations.call_coverage.facts(snapshot),
            unmapped_relation_directions,
            external_relation_facts: relations.external_totals[scope.0].select(query.tests),
            unplaced_relation_facts: relations.unplaced[scope.0].select(query.tests),
            internal_relation_facts: self.internal_relation_facts.select(query.tests),
            nodes,
            edges,
        })
    }
}

fn scope_endpoints(tree: &Tree, scope: NodeId) -> Vec<Option<Endpoint>> {
    let mut endpoints = vec![None; tree.nodes.len()];
    for &child in &tree.nodes[scope.0].children {
        mark_subtree(tree, child, Endpoint::Child(child), &mut endpoints);
    }
    let mut branch = scope;
    while let Some(parent) = tree.nodes[branch.0].parent {
        for &sibling in &tree.nodes[parent.0].children {
            if sibling != branch {
                mark_subtree(tree, sibling, Endpoint::Outside(sibling), &mut endpoints);
            }
        }
        branch = parent;
    }
    endpoints
}

fn mark_subtree(tree: &Tree, root: NodeId, endpoint: Endpoint, endpoints: &mut [Option<Endpoint>]) {
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        endpoints[node.0] = Some(endpoint);
        pending.extend(&tree.nodes[node.0].children);
    }
}
