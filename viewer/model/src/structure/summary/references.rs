use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use sha2::{Digest, Sha256};

use gosanja_structure_graph::{LayoutEdge, order};

use crate::{PageRequest, query::page_window};

use super::super::tree::common_directory;
use super::super::{EdgeReferenceSite, NodeId, StructureError, StructureModel};
use super::{ReferenceFilter, Selection, Summary, SummaryError, SummaryPage, SummaryView};

#[derive(Debug)]
pub(super) struct ReferencePair {
    pub from: NodeId,
    pub to: NodeId,
    edge: usize,
    sites: Vec<usize>,
}

pub(super) fn reference_pairs(graph: &StructureModel<'_>) -> Vec<ReferencePair> {
    graph
        .data
        .projection
        .edges
        .iter()
        .enumerate()
        .filter_map(|(index, edge)| {
            if edge.from == edge.to {
                return None;
            }
            let target = graph.data.tree.info(edge.to)?.path;
            let sites: Vec<_> = edge
                .sites
                .iter()
                .enumerate()
                .filter(|(_, site)| {
                    site.reference(graph.snapshot)
                        .site
                        .target
                        .is_some_and(|def| def.file == target)
                })
                .map(|(index, _)| index)
                .collect();
            (!sites.is_empty()).then_some(ReferencePair {
                from: edge.from,
                to: edge.to,
                edge: index,
                sites,
            })
        })
        .collect()
}

impl ReferencePair {
    pub(super) fn evidence<'a>(
        &'a self,
        summary: &'a Summary<'_>,
    ) -> impl Iterator<Item = EdgeReferenceSite<'a>> {
        let sites = &summary.graph.data.projection.edges[self.edge].sites;
        self.sites
            .iter()
            .map(|&index| sites[index].reference(summary.graph.snapshot))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CycleCounts {
    /// Distinct files appearing at either endpoint of an eligible inter-file reference.
    pub participating_files: usize,
    pub files_in_cycles: usize,
    pub groups: usize,
    pub largest: usize,
}

impl CycleCounts {
    pub(super) fn from_groups(participating_files: usize, groups: &[BTreeSet<NodeId>]) -> Self {
        Self {
            participating_files,
            files_in_cycles: groups.iter().map(BTreeSet::len).sum(),
            groups: groups.len(),
            largest: groups.first().map_or(0, BTreeSet::len),
        }
    }
}

/// A group of mutually reachable files with a scope tied to the original query.
#[derive(Debug)]
pub struct Cycle<'a, 'snapshot> {
    summary: &'a Summary<'snapshot>,
    members: BTreeSet<NodeId>,
    filter: ReferenceFilter,
}

impl<'a, 'snapshot> Cycle<'a, 'snapshot> {
    /// A URL-safe identity derived from the ordered, framed member paths.
    ///
    /// Resolve it in a view of the same parent scope and reference basis.
    #[must_use]
    pub fn id(&self) -> String {
        let mut hash = Sha256::new();
        for &node in &self.members {
            let path = self.summary.path(node).as_bytes();
            hash.update((path.len() as u64).to_be_bytes());
            hash.update(path);
        }
        let mut id = String::from("cycle-");
        for byte in hash.finalize() {
            write!(id, "{byte:02x}").expect("writing to a string succeeds");
        }
        id
    }

    /// Returns member paths in canonical order.
    #[must_use]
    pub fn files(&self) -> Vec<&'a str> {
        self.members
            .iter()
            .map(|&node| self.summary.path(node))
            .collect()
    }

    /// The narrowest directory that contains the complete group.
    #[must_use]
    pub fn directory(&self) -> &'a str {
        let mut directories = self
            .members
            .iter()
            .map(|&node| directory(self.summary.path(node)));
        let shared = directories
            .next()
            .map_or("", |first| directories.fold(first, common_directory));
        if shared.is_empty() { "." } else { shared }
    }

    /// Selects exactly the cycle's files under the originating reference filter.
    #[must_use]
    pub fn view(&self) -> SummaryView<'a, 'snapshot> {
        SummaryView {
            summary: self.summary,
            members: self.members.clone(),
            selection: Selection::Cycle,
            filter: self.filter,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FanIn<'a> {
    /// A file path or the name of a declared policy module.
    pub item: &'a str,
    pub depending_files: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileDependency<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub references: usize,
}

pub(super) fn directory(path: &str) -> &str {
    path.rsplit_once('/').map_or(".", |(parent, _)| parent)
}

impl<'a, 'snapshot> SummaryView<'a, 'snapshot> {
    #[must_use]
    pub fn cycle_counts(&self) -> CycleCounts {
        let (participating_files, groups) = self.components();
        CycleCounts::from_groups(participating_files, &groups)
    }

    /// Lists cycles by size, then by the paths of their members.
    ///
    /// # Errors
    /// Returns an error for an invalid page size.
    pub fn cycles(
        &self,
        request: PageRequest,
    ) -> Result<SummaryPage<Cycle<'a, 'snapshot>>, SummaryError> {
        let items = self
            .components()
            .1
            .into_iter()
            .map(|members| Cycle {
                summary: self.summary,
                members,
                filter: self.filter,
            })
            .collect();
        SummaryPage::new(items, request)
    }

    /// Reopens a cycle in this view by the identity returned from `Cycle::id`.
    ///
    /// Returns `None` if that membership is no longer a cycle in the selected view.
    #[must_use]
    pub fn cycle_by_id(&self, id: &str) -> Option<Cycle<'a, 'snapshot>> {
        self.components()
            .1
            .into_iter()
            .map(|members| Cycle {
                summary: self.summary,
                members,
                filter: self.filter,
            })
            .find(|cycle| cycle.id() == id)
    }

    pub(super) fn components(&self) -> (usize, Vec<BTreeSet<NodeId>>) {
        let pairs: Vec<_> = self.internal_pairs().collect();
        let endpoints: BTreeSet<_> = pairs.iter().flat_map(|pair| [pair.from, pair.to]).collect();
        let positions: BTreeMap<_, _> = endpoints
            .iter()
            .enumerate()
            .map(|(i, &node)| (node, i))
            .collect();
        let edges: Vec<_> = pairs
            .into_iter()
            .map(|pair| LayoutEdge {
                from: positions[&pair.from],
                to: positions[&pair.to],
                layer_constraint: true,
                weight: None,
            })
            .collect();
        let components = order(&vec![""; endpoints.len()], &edges, false);
        let mut groups = BTreeMap::<_, BTreeSet<_>>::new();
        for (&node, ranked) in endpoints.iter().zip(components) {
            groups.entry(ranked.component).or_default().insert(node);
        }
        let mut groups: Vec<_> = groups
            .into_values()
            .filter(|group| group.len() > 1)
            .collect();
        groups.sort_by(|left, right| right.len().cmp(&left.len()).then_with(|| left.cmp(right)));
        (endpoints.len(), groups)
    }

    /// Lists the most depended-on files in this scope, including dependencies from other scopes.
    ///
    /// # Errors
    /// Returns an error for an invalid page size.
    pub fn file_fan_in(
        &self,
        request: PageRequest,
    ) -> Result<SummaryPage<FanIn<'a>>, SummaryError> {
        let items = self.file_fan_in_rows();
        SummaryPage::new(items, request)
    }

    pub(super) fn file_fan_in_rows(&self) -> Vec<FanIn<'a>> {
        let mut counts = BTreeMap::new();
        for pair in self.incoming_pairs() {
            *counts.entry(pair.to).or_insert(0) += 1;
        }
        let items = counts
            .into_iter()
            .map(|(node, depending_files)| FanIn {
                item: self.summary.path(node),
                depending_files,
            })
            .collect();
        rank(items)
    }

    /// Lists declared policy modules by the number of distinct files depending on their members.
    ///
    /// # Errors
    /// Returns an error for an invalid page size.
    pub fn module_fan_in(
        &self,
        request: PageRequest,
    ) -> Result<SummaryPage<FanIn<'a>>, SummaryError> {
        let items = self.module_fan_in_rows();
        SummaryPage::new(items, request)
    }

    pub(super) fn module_fan_in_rows(&self) -> Vec<FanIn<'a>> {
        let incoming: Vec<_> = self.incoming_pairs().collect();
        let items = self
            .summary
            .modules
            .iter()
            .filter(|(_, members)| !members.files.is_disjoint(&self.members))
            .filter_map(|(item, members)| {
                let sources: BTreeSet<_> = incoming
                    .iter()
                    .filter(|pair| {
                        members.files.contains(&pair.to) && !members.files.contains(&pair.from)
                    })
                    .map(|pair| pair.from)
                    .collect();
                (!sources.is_empty()).then_some(FanIn {
                    item,
                    depending_files: sources.len(),
                })
            })
            .collect();
        rank(items)
    }

    /// Lists the dependencies between member files of the selected scope.
    ///
    /// # Errors
    /// Returns an error for an invalid page size.
    pub fn file_dependencies(
        &self,
        request: PageRequest,
    ) -> Result<SummaryPage<FileDependency<'a>>, SummaryError> {
        let items = self
            .internal_pairs()
            .map(|pair| FileDependency {
                from: self.summary.path(pair.from),
                to: self.summary.path(pair.to),
                references: pair.sites.len(),
            })
            .collect();
        SummaryPage::new(items, request)
    }

    /// Lists recorded reference sites for one shown direction between member files.
    ///
    /// # Errors
    /// Returns an error for an invalid page size or a pair outside the selected view.
    pub fn file_dependency_sites(
        &self,
        from: &str,
        to: &str,
        request: PageRequest,
    ) -> Result<SummaryPage<EdgeReferenceSite<'a>>, SummaryError> {
        let source = self.summary.node(from);
        let target = self.summary.node(to);
        let pair = self
            .internal_pairs()
            .find(|pair| Some(pair.from) == source && Some(pair.to) == target)
            .ok_or(SummaryError::Projection(StructureError::UnknownEdge))?;
        let total = pair.sites.len();
        let (range, next_offset) = page_window(total, request).map_err(SummaryError::Query)?;
        let items = pair
            .evidence(self.summary)
            .skip(range.start)
            .take(range.len())
            .collect();
        Ok(SummaryPage {
            items,
            total,
            next_offset,
        })
    }

    pub(super) fn shown_pairs(&self) -> impl Iterator<Item = &'a ReferencePair> + '_ {
        self.summary
            .pairs
            .iter()
            .filter(|pair| self.includes(pair.from) && self.includes(pair.to))
    }

    pub(super) fn internal_pairs(&self) -> impl Iterator<Item = &'a ReferencePair> + '_ {
        self.incoming_pairs()
            .filter(|pair| self.members.contains(&pair.from))
    }

    fn incoming_pairs(&self) -> impl Iterator<Item = &'a ReferencePair> + '_ {
        self.shown_pairs()
            .filter(|pair| self.members.contains(&pair.to))
    }
}

fn rank(mut items: Vec<FanIn<'_>>) -> Vec<FanIn<'_>> {
    items.sort_by(|left, right| {
        right
            .depending_files
            .cmp(&left.depending_files)
            .then(left.item.cmp(right.item))
    });
    items
}
