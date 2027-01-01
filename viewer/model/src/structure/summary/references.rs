use std::collections::{BTreeMap, BTreeSet};

use sha2::{Digest, Sha256};

use gosanja_schema::snapshot::RefRole;
use gosanja_structure_graph::{Counts, DEFAULT_EXCLUDED_KINDS, LayoutEdge, order, splits};

use crate::{PageRequest, SnapshotModel, query::page_window};

use super::super::tree::common_directory;
use super::super::{EdgeReferenceSite, NodeId, StructureError, StructureModel};
use super::dependencies::matches_roles;
use super::{
    ReferenceFilter, Selection, Summary, SummaryError, SummaryPage, SummaryView, digest_label,
};

#[derive(Debug)]
pub(super) struct ReferencePair {
    pub from: NodeId,
    pub to: NodeId,
    edge: usize,
    sites: Vec<usize>,
    cycle_sites: Counts,
    excluded_kind: bool,
}

enum CycleTarget {
    Counted,
    ExcludedKind,
    Inherited,
}

// File projection already requires declarations or group members to share
// a file. A path inherited from a parent alone provides no cycle evidence.
fn cycle_target(snapshot: &SnapshotModel, id: usize) -> CycleTarget {
    let entity = &snapshot.tables.entities[id];
    if entity.def.is_none() && entity.decls.is_none() && snapshot.entities[id].members.is_empty() {
        CycleTarget::Inherited
    } else if entity
        .kind
        .as_deref()
        .is_some_and(|kind| DEFAULT_EXCLUDED_KINDS.contains(&kind))
    {
        CycleTarget::ExcludedKind
    } else {
        CycleTarget::Counted
    }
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
            let snapshot = graph.snapshot;
            let mut cycle_sites = Counts::default();
            let mut excluded_kind = false;
            let mut sites = Vec::new();
            for (at, site) in edge.sites.iter().enumerate() {
                let id = snapshot.relations[site.row].to as usize;
                if snapshot.tables.entities[id].def.is_some() {
                    sites.push(at);
                }
                match cycle_target(snapshot, id) {
                    CycleTarget::Counted => {
                        cycle_sites.recorded += 1;
                        cycle_sites.production += usize::from(!site.test);
                    }
                    CycleTarget::ExcludedKind => excluded_kind = true,
                    CycleTarget::Inherited => {}
                }
            }
            (cycle_sites.recorded > 0 || excluded_kind).then_some(ReferencePair {
                from: edge.from,
                to: edge.to,
                edge: index,
                cycle_sites,
                excluded_kind,
                sites,
            })
        })
        .collect()
}

impl ReferencePair {
    pub(super) fn has_test_sites(&self) -> bool {
        self.cycle_sites.production != self.cycle_sites.recorded
    }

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

/// The effect of removing every eligible site in a single file direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CycleSplit<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub references: usize,
    /// Unordered file pairs that would cease to be mutually reachable.
    pub lost_pairs: usize,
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
    pub(super) summary: &'a Summary<'snapshot>,
    pub(super) members: BTreeSet<NodeId>,
    pub(super) filter: ReferenceFilter,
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
        digest_label("cycle-", hash)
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
            capture_filter: None,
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

    fn cycle_scope(&self) -> impl Iterator<Item = &'a ReferencePair> + '_ {
        self.visible_pairs()
            .filter(|pair| self.members.contains(&pair.from) && self.members.contains(&pair.to))
    }

    pub(super) fn excludes_test_sites(&self) -> bool {
        self.filter == ReferenceFilter::ExcludeTests && self.summary.policy_tests.is_none()
    }

    fn cycle_site_count(&self, pair: &ReferencePair) -> usize {
        if self.excludes_test_sites() {
            pair.cycle_sites.production
        } else {
            pair.cycle_sites.recorded
        }
    }

    fn cycle_pairs(&self) -> impl Iterator<Item = &'a ReferencePair> + '_ {
        self.cycle_scope()
            .filter(|pair| self.cycle_site_count(pair) != 0)
    }

    /// Whether a target on a projected file direction counts in the selected
    /// cycle. Returns `None` outside a cycle or for an unknown target.
    #[must_use]
    pub fn counts_in_cycle(&self, target: &str) -> Option<bool> {
        if self.selection != Selection::Cycle {
            return None;
        }
        let snapshot = self.summary.graph.snapshot;
        let id = snapshot.entity_index(target)?;
        Some(matches!(cycle_target(snapshot, id), CycleTarget::Counted))
    }

    /// The default exclusions when they affect at least one site in this view.
    #[must_use]
    pub fn cycle_excluded_kinds(&self) -> &'static [&'static str] {
        if self.cycle_scope().any(|pair| pair.excluded_kind) {
            DEFAULT_EXCLUDED_KINDS
        } else {
            &[]
        }
    }

    /// For a selected cycle, list directions by decreasing impact, then by
    /// increasing site count. Returns `None` outside a cycle or above the
    /// interactive limit of 1,048,576 files times directions.
    #[must_use]
    pub fn cycle_splits(&self) -> Option<Vec<CycleSplit<'a>>> {
        if self.selection != Selection::Cycle {
            return None;
        }
        // The split search can traverse every edge for each of two trees'
        // candidate edges per vertex. A cycle has at least two members and
        // at least one outgoing direction per member.
        let limit = 1_048_576 / self.members.len();
        if self.members.len() > limit {
            return None;
        }
        let sites: BTreeMap<_, _> = self
            .cycle_pairs()
            .take(limit + 1)
            .map(|pair| ((pair.from.0, pair.to.0), self.cycle_site_count(pair)))
            .collect();
        if sites.len() > limit {
            return None;
        }
        let total = self.members.len() * (self.members.len() - 1) / 2;
        let mut rows: Vec<_> = splits(sites.keys().copied())
            .into_iter()
            .map(|split| CycleSplit {
                from: self.summary.path(NodeId(split.edge.0)),
                to: self.summary.path(NodeId(split.edge.1)),
                references: sites[&split.edge],
                lost_pairs: total - split.pairs(),
            })
            .collect();
        rows.sort_by_key(|row| (std::cmp::Reverse(row.lost_pairs), row.references));
        Some(rows)
    }

    pub(super) fn components(&self) -> (usize, Vec<BTreeSet<NodeId>>) {
        let pairs: Vec<_> = self.cycle_pairs().collect();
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
        self.filtered_file_fan_in(&[], request)
    }

    /// Lists the most depended-on files, counting only references of the selected roles.
    ///
    /// # Errors
    /// Returns an error for an invalid page size.
    pub fn filtered_file_fan_in(
        &self,
        roles: &[RefRole],
        request: PageRequest,
    ) -> Result<SummaryPage<FanIn<'a>>, SummaryError> {
        let items = self.fan_in_rows(|pair| {
            roles.is_empty()
                || pair
                    .evidence(self.summary)
                    .any(|row| matches_roles(row.roles, roles))
        });
        SummaryPage::new(items, request)
    }

    pub(super) fn file_fan_in_rows(&self) -> Vec<FanIn<'a>> {
        self.fan_in_rows(|_| true)
    }

    fn fan_in_rows(&self, counts_pair: impl Fn(&ReferencePair) -> bool) -> Vec<FanIn<'a>> {
        let mut counts = BTreeMap::new();
        for pair in self.incoming_pairs().filter(|pair| counts_pair(pair)) {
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
        self.visible_pairs().filter(|pair| !pair.sites.is_empty())
    }

    fn visible_pairs(&self) -> impl Iterator<Item = &'a ReferencePair> + '_ {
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
