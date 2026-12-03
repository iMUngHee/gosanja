use std::collections::BTreeMap;

use gosanja_schema::snapshot::Layer;
use gosanja_structure_graph::{Counts, LayoutEdge, NodeOrder, ReferenceSite, order};

use crate::coverage::CoverageSlice;
use crate::query::page_window;
use crate::{Coverage, PageRequest};

use super::{Scope, StructureError, StructureModel, StructureQuery, TestView};

/// A handle in the model's canonical module or file order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeId {
    Module(usize),
    File(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endpoint {
    Child(NodeId),
    /// A placed file in the snapshot outside the selected module.
    Outside,
}

/// Counts after applying the selected test filter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SelectionCount {
    pub shown: usize,
    pub hidden: usize,
}

impl SelectionCount {
    fn from_counts(count: Counts, tests: TestView) -> Self {
        let shown = match tests {
            TestView::Include => count.recorded,
            TestView::HideTests => count.production,
        };
        Self {
            shown,
            hidden: count.recorded - shown,
        }
    }

    fn add(&mut self, other: Self) {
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

/// Snapshot-wide observation limits for the structure projection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructureCoverage<'a> {
    pub snapshot: Coverage<'a>,
    /// A reference whose site or local target has no file placement.
    pub unassigned: SelectionCount,
    /// A reference from a placed file to a recorded external target.
    pub external: SelectionCount,
}

/// A child in the root module list or in the selected module's file list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node<'a> {
    pub id: NodeId,
    pub path: &'a str,
    /// The recorded scope or the caller's cluster name. An empty string is unscoped.
    pub cluster: &'a str,
    pub totals: Totals,
    pub order: NodeOrder,
}

/// One visible direction between children or between a child and the outside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge<'a> {
    /// A handle valid within the view that produced this edge.
    pub id: usize,
    pub from: Endpoint,
    pub to: Endpoint,
    pub references: SelectionCount,
    sites: Vec<ReferenceSite<'a>>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct EdgePage<'a> {
    pub items: Vec<ReferenceSite<'a>>,
    pub counts: SelectionCount,
    pub next_offset: Option<usize>,
}

#[derive(Debug)]
pub struct View<'a> {
    pub query: StructureQuery,
    pub totals: Totals,
    pub coverage: StructureCoverage<'a>,
    nodes: Vec<Node<'a>>,
    edges: Vec<Edge<'a>>,
}

impl<'a> View<'a> {
    /// Children in canonical node order. Use each child's order to lay out the map.
    #[must_use]
    pub fn nodes(&self) -> &[Node<'a>] {
        &self.nodes
    }

    #[must_use]
    pub fn edges(&self) -> &[Edge<'a>] {
        &self.edges
    }

    /// Pages the recorded file and byte-column range for each visible reference site.
    ///
    /// The page is sorted by file and range, and repeated recorded observations remain separate.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown edge handle or an invalid page size.
    pub fn edge_sites(
        &self,
        edge: usize,
        request: PageRequest,
    ) -> Result<EdgePage<'a>, StructureError> {
        let edge = self.edges.get(edge).ok_or(StructureError::UnknownEdge)?;
        let (range, next_offset) =
            page_window(edge.sites.len(), request).map_err(|_| StructureError::InvalidLimit)?;
        Ok(EdgePage {
            items: edge.sites[range].to_vec(),
            counts: edge.references,
            next_offset,
        })
    }
}

struct ScopeProjection<'a> {
    totals: Totals,
    nodes: Vec<Node<'a>>,
    by_file: Vec<Option<usize>>,
    edges: BTreeMap<(Option<usize>, Option<usize>), Aggregate<'a>>,
}

#[derive(Default)]
struct Aggregate<'a> {
    counts: SelectionCount,
    sites: Vec<ReferenceSite<'a>>,
}

impl StructureModel<'_> {
    /// Aggregates recorded file pairs into the root module graph or one module's file graph.
    ///
    /// # Errors
    ///
    /// Returns an error if the module handle is invalid for this structure model.
    pub fn view(&self, query: StructureQuery) -> Result<View<'_>, StructureError> {
        let mut projection = ScopeProjection::new(self, query.scope)?;
        projection.tally(self, query.tests);
        let snapshot = self.snapshot.coverage(
            &self.snapshot.all_scopes(),
            &[Layer::Base],
            CoverageSlice {
                observed: !self.files.is_empty(),
                test_layers: if query.tests == TestView::HideTests {
                    &[Layer::Syntax, Layer::Build]
                } else {
                    &[]
                },
                ..CoverageSlice::default()
            },
        );
        let coverage = StructureCoverage {
            snapshot,
            unassigned: SelectionCount::from_counts(self.projection.unassigned, query.tests),
            external: SelectionCount::from_counts(self.external, query.tests),
        };
        Ok(projection.finish(query, coverage))
    }
}

impl<'a> ScopeProjection<'a> {
    fn new(model: &'a StructureModel<'_>, scope: Scope) -> Result<Self, StructureError> {
        let node = |id, path: &'a str, cluster: &'a str| Node {
            id,
            path,
            cluster,
            totals: Totals::default(),
            order: NodeOrder {
                component: 0,
                layer: 0,
                ordinal: 0,
            },
        };
        let mut by_file = vec![None; model.files.len()];
        let nodes = match scope {
            Scope::Root => {
                for (slot, file) in by_file.iter_mut().zip(&model.files) {
                    *slot = Some(file.module);
                }
                model
                    .modules
                    .iter()
                    .enumerate()
                    .map(|(id, module)| node(NodeId::Module(id), &module.path, &module.cluster))
                    .collect()
            }
            Scope::Module(id) => {
                let module = model.modules.get(id).ok_or(StructureError::UnknownModule)?;
                module
                    .files
                    .iter()
                    .enumerate()
                    .map(|(child, &file)| {
                        by_file[file] = Some(child);
                        node(NodeId::File(file), model.files[file].path, &module.cluster)
                    })
                    .collect()
            }
        };
        Ok(Self {
            totals: Totals::default(),
            nodes,
            by_file,
            edges: BTreeMap::new(),
        })
    }

    fn tally(&mut self, model: &'a StructureModel<'_>, tests: TestView) {
        for (file, child) in model.files.iter().zip(&self.by_file) {
            if let Some(child) = child {
                let count = SelectionCount::from_counts(
                    Counts {
                        recorded: 1,
                        production: usize::from(!file.test),
                    },
                    tests,
                );
                self.totals.files.add(count);
                self.nodes[*child].totals.files.add(count);
            }
        }
        for (&(from, to), edge) in &model.projection.edges {
            let pair = (self.by_file[from], self.by_file[to]);
            let count = SelectionCount::from_counts(edge.counts, tests);
            match pair {
                (None, None) => continue,
                (Some(from), Some(to)) => {
                    self.totals.internal.add(count);
                    if from == to {
                        self.nodes[from].totals.internal.add(count);
                        continue;
                    }
                    self.nodes[from].totals.outgoing.add(count);
                    self.nodes[to].totals.incoming.add(count);
                }
                (Some(from), None) => {
                    self.totals.outgoing.add(count);
                    self.nodes[from].totals.outgoing.add(count);
                }
                (None, Some(to)) => {
                    self.totals.incoming.add(count);
                    self.nodes[to].totals.incoming.add(count);
                }
            }
            let aggregate = self.edges.entry(pair).or_default();
            aggregate.counts.add(count);
            aggregate.sites.extend(
                edge.sites
                    .iter()
                    .copied()
                    .filter(|site| tests.accepts(site.test)),
            );
        }
    }

    fn finish(self, query: StructureQuery, coverage: StructureCoverage<'a>) -> View<'a> {
        let mut layout_ids = Vec::with_capacity(self.nodes.len());
        let mut clusters = Vec::new();
        for node in &self.nodes {
            let id = (node.totals.files.shown > 0).then(|| {
                let id = clusters.len();
                clusters.push(node.cluster);
                id
            });
            layout_ids.push(id);
        }
        let mut layout_edges = Vec::new();
        let mut edges = Vec::new();
        let endpoint = |child: Option<usize>| match child {
            Some(id) => Endpoint::Child(self.nodes[id].id),
            None => Endpoint::Outside,
        };
        for ((from, to), mut aggregate) in self.edges {
            if aggregate.counts.shown == 0 {
                continue;
            }
            if let (Some(from), Some(to)) = (
                from.and_then(|id| layout_ids[id]),
                to.and_then(|id| layout_ids[id]),
            ) {
                layout_edges.push(LayoutEdge {
                    from,
                    to,
                    layer_constraint: true,
                    // Layout weights are bounded independently of the exact reference counts.
                    weight: Some(u32::try_from(aggregate.counts.shown).unwrap_or(u32::MAX)),
                });
            }
            aggregate.sites.sort_unstable();
            edges.push(Edge {
                id: edges.len(),
                from: endpoint(from),
                to: endpoint(to),
                references: aggregate.counts,
                sites: aggregate.sites,
            });
        }
        let nodes = self
            .nodes
            .into_iter()
            .filter(|node| node.totals.files.shown > 0)
            .zip(order(&clusters, &layout_edges, false))
            .map(|(mut node, order)| {
                node.order = order;
                node
            })
            .collect();
        View {
            query,
            totals: self.totals,
            coverage,
            nodes,
            edges,
        }
    }
}
