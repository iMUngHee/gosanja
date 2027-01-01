use std::collections::BTreeMap;

use gosanja_schema::position::Site;
use gosanja_schema::snapshot::RefRole;

use crate::{Direction, PageRequest};

use super::super::{DefinitionLocation, EdgeReferenceSite, NodeId, StructureError, TestView};
use super::references::{ReferencePair, directory};
use super::{ItemCounts, SummaryError, SummaryPage, SummaryView};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DependencySelection<'a> {
    Scope,
    File(&'a str),
    Definition(&'a str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DependencyGrouping {
    DependingFile,
    ReferencedDefinition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DependencyItem<'a> {
    DependingFile(Option<&'a str>),
    ReferencedDefinition(&'a str),
    UnplacedTarget(&'a str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct DependencySite<'a> {
    pub site: Option<&'a Site>,
    pub from: &'a str,
    pub to: &'a str,
    pub provenance: &'a str,
    pub target: Option<DefinitionLocation<'a>>,
    pub roles: Option<&'a [RefRole]>,
}

impl<'a> From<EdgeReferenceSite<'a>> for DependencySite<'a> {
    fn from(row: EdgeReferenceSite<'a>) -> Self {
        Self {
            site: Some(row.site.site),
            from: row.from,
            to: row.to,
            provenance: row.provenance,
            target: row.site.target,
            roles: row.roles,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DependencyRoleCount {
    pub role: Option<RefRole>,
    pub references: usize,
    pub unlocated: usize,
}

#[derive(Debug)]
pub struct DependencyGroup<'a> {
    pub item: DependencyItem<'a>,
    pub references: usize,
    pub unlocated: usize,
    pub unplaced_targets: usize,
    sites: &'a [DependencySite<'a>],
}

impl<'a> DependencyGroup<'a> {
    /// Counts every recorded role carried by the retained observations.
    #[must_use]
    pub fn role_counts(&self) -> Vec<DependencyRoleCount> {
        role_counts(self.sites.iter())
    }

    /// Lists the group's observations under its originating selection and filter.
    ///
    /// # Errors
    /// Returns an error for an invalid page size.
    pub fn evidence(
        &self,
        request: PageRequest,
    ) -> Result<SummaryPage<DependencySite<'a>>, SummaryError> {
        SummaryPage::from_slice(self.sites, request)
    }
}

#[derive(Debug, Default)]
pub struct Dependencies<'a> {
    pub references: usize,
    pub unlocated: usize,
    pub unplaced_targets: usize,
    groups: BTreeMap<DependencyItem<'a>, Vec<DependencySite<'a>>>,
}

impl<'a> Dependencies<'a> {
    pub(super) fn push(&mut self, row: DependencySite<'a>, grouping: DependencyGrouping) {
        let item = match grouping {
            DependencyGrouping::DependingFile => {
                DependencyItem::DependingFile(row.site.map(Site::file))
            }
            DependencyGrouping::ReferencedDefinition if row.target.is_some() => {
                DependencyItem::ReferencedDefinition(row.to)
            }
            DependencyGrouping::ReferencedDefinition => DependencyItem::UnplacedTarget(row.to),
        };
        self.references += usize::from(row.site.is_some());
        self.unlocated += usize::from(row.site.is_none());
        self.unplaced_targets += usize::from(row.target.is_none());
        self.groups.entry(item).or_default().push(row);
    }

    pub(super) fn sort_groups(&mut self) {
        for group in self.groups.values_mut() {
            group.sort();
        }
    }

    /// Counts every recorded role across all groups in this query.
    #[must_use]
    pub fn role_counts(&self) -> Vec<DependencyRoleCount> {
        role_counts(self.groups.values().flatten())
    }

    /// Lists groups by located reference count and then their recorded identity.
    ///
    /// # Errors
    /// Returns an error for an invalid page size.
    pub fn groups(
        &self,
        request: PageRequest,
    ) -> Result<SummaryPage<DependencyGroup<'_>>, SummaryError> {
        let mut items: Vec<_> = self
            .groups
            .iter()
            .map(|(&item, sites)| {
                let unlocated = sites.iter().take_while(|row| row.site.is_none()).count();
                DependencyGroup {
                    item,
                    references: sites.len() - unlocated,
                    unlocated,
                    unplaced_targets: sites.iter().filter(|row| row.target.is_none()).count(),
                    sites,
                }
            })
            .collect();
        items.sort_by(|left, right| {
            right
                .references
                .cmp(&left.references)
                .then(left.item.cmp(&right.item))
        });
        SummaryPage::new(items, request)
    }
}

impl<'a> SummaryView<'a, '_> {
    /// Counts the recorded files and primary definitions for one shown card or scope.
    ///
    /// # Errors
    /// Returns an error if the selection is outside the scope or has no recorded definition.
    pub fn item_counts(
        &self,
        selection: DependencySelection<'_>,
    ) -> Result<ItemCounts, SummaryError> {
        let snapshot = self.summary.graph.snapshot;
        match selection {
            DependencySelection::Scope => Ok(self.counts()),
            DependencySelection::File(path) if self.contains(path) => Ok(ItemCounts {
                files: 1,
                definitions: snapshot.definitions_in_file(path).count(),
            }),
            DependencySelection::File(_) => Err(SummaryError::UnknownScope),
            DependencySelection::Definition(key) => {
                let files = self.definition_files(key)?;
                Ok(ItemCounts {
                    files,
                    definitions: 1,
                })
            }
        }
    }

    /// Groups dependencies in one direction for a scope, file or recorded definition.
    ///
    /// A scope groups dependencies that cross its boundary. Definition selections use recorded
    /// member reference evidence and retain rows without a location separately.
    ///
    /// # Errors
    /// Returns an error if the selection is outside the scope or has no recorded definition.
    pub fn dependencies(
        &self,
        selection: DependencySelection<'_>,
        direction: Direction,
        grouping: DependencyGrouping,
    ) -> Result<Dependencies<'a>, SummaryError> {
        self.filtered_dependencies(selection, direction, grouping, &[])
    }

    /// Groups reference sites whose files have the two named parent directories.
    #[must_use]
    pub fn named_directory_dependency(
        &self,
        from: &str,
        to: &str,
        grouping: DependencyGrouping,
        roles: &[RefRole],
    ) -> Dependencies<'a> {
        let mut result = Dependencies::default();
        for pair in self.internal_pairs() {
            if self.directory_endpoints(pair) == (from, to) {
                for site in pair
                    .evidence(self.summary)
                    .filter(|site| matches_roles(site.roles, roles))
                {
                    result.push(DependencySite::from(site), grouping);
                }
            }
        }
        result.sort_groups();
        result
    }

    /// Counts the same sites as [`Self::named_directory_dependency`] for several directions.
    pub fn named_directory_counts<'key>(
        &'key self,
        directions: impl IntoIterator<Item = (&'key str, &'key str)>,
        roles: &[RefRole],
    ) -> BTreeMap<(&'key str, &'key str), usize> {
        let mut counts: BTreeMap<_, _> = directions.into_iter().map(|pair| (pair, 0)).collect();
        if !counts.is_empty() {
            for pair in self.internal_pairs() {
                if let Some(count) = counts.get_mut(&self.directory_endpoints(pair)) {
                    *count += pair
                        .evidence(self.summary)
                        .filter(|site| matches_roles(site.roles, roles))
                        .count();
                }
            }
        }
        counts
    }

    fn directory_endpoints(&self, pair: &ReferencePair) -> (&'a str, &'a str) {
        (
            directory(self.summary.path(pair.from)),
            directory(self.summary.path(pair.to)),
        )
    }

    /// Groups dependencies under the view's test basis and any selected reference roles.
    ///
    /// # Errors
    /// Returns an error if the selection is outside the scope or has no recorded definition.
    pub fn filtered_dependencies(
        &self,
        selection: DependencySelection<'_>,
        direction: Direction,
        grouping: DependencyGrouping,
        roles: &[RefRole],
    ) -> Result<Dependencies<'a>, SummaryError> {
        let mut result = Dependencies::default();
        if let DependencySelection::Definition(key) = selection {
            self.definition_files(key)?;
            let graph = &self.summary.graph;
            let neighbors = graph
                .definition_neighbors(key, direction, TestView::Include)
                .map_err(SummaryError::Projection)?;
            for observation in neighbors.observations() {
                if !matches_roles(observation.roles, roles) {
                    continue;
                }
                let row = observation.evidence;
                let definition = graph
                    .snapshot
                    .entity_index(row.to)
                    .and_then(|id| graph.snapshot.tables.entities[id].def.as_ref())
                    .map(DefinitionLocation::from);
                let source = row.site.and_then(|site| self.summary.node(site.file()));
                let target = definition.and_then(|def| self.summary.node(def.file));
                if source
                    .into_iter()
                    .chain(target)
                    .all(|node| self.includes(node))
                {
                    result.push(
                        DependencySite {
                            site: row.site,
                            from: row.from,
                            to: row.to,
                            provenance: row.provenance,
                            target: definition,
                            roles: observation.roles,
                        },
                        grouping,
                    );
                }
            }
        } else {
            let file = if let DependencySelection::File(path) = selection {
                Some(self.member(path)?)
            } else {
                None
            };
            for (_, row) in self.crossing_sites(file, direction, roles) {
                result.push(row, grouping);
            }
        }
        result.sort_groups();
        Ok(result)
    }

    pub(super) fn member(&self, path: &str) -> Result<NodeId, SummaryError> {
        self.summary
            .node(path)
            .filter(|node| self.members.contains(node))
            .ok_or(SummaryError::UnknownScope)
    }

    /// Visible references between a member file, or the whole scope, and the file on the other
    /// side of its boundary.
    pub(super) fn crossing_sites<'q>(
        &'q self,
        file: Option<NodeId>,
        direction: Direction,
        roles: &'q [RefRole],
    ) -> impl Iterator<Item = (NodeId, DependencySite<'a>)> + 'q {
        let selected =
            move |node| file.map_or_else(|| self.members.contains(&node), |file| file == node);
        self.shown_pairs()
            .filter_map(move |pair| {
                let (inside, outside) = match direction {
                    Direction::Incoming => (pair.to, pair.from),
                    Direction::Outgoing => (pair.from, pair.to),
                };
                (selected(inside) && !selected(outside)).then_some((outside, pair))
            })
            .flat_map(move |(outside, pair)| {
                pair.evidence(self.summary)
                    .filter(move |row| matches_roles(row.roles, roles))
                    .map(move |row| (outside, DependencySite::from(row)))
            })
    }

    // Multi-file declarations share one key. Query the key directly without
    // assigning the entity to an arbitrary card on the map.
    fn definition_files(&self, key: &str) -> Result<usize, SummaryError> {
        let snapshot = self.summary.graph.snapshot;
        let row = snapshot
            .entity_index(key)
            .map(|id| &snapshot.tables.entities[id])
            .ok_or(SummaryError::Projection(StructureError::UnknownDefinition))?;
        if let Some(def) = &row.def {
            return self
                .contains(&def.file)
                .then_some(1)
                .ok_or(SummaryError::UnknownScope);
        }
        let declarations = row
            .decls
            .as_ref()
            .ok_or(SummaryError::Projection(StructureError::UnknownDefinition))?;
        let files = declarations
            .iter()
            .map(|site| site.file.as_str())
            .filter(|path| {
                self.contains(path)
                    && self
                        .summary
                        .node(path)
                        .is_some_and(|node| self.includes(node))
            })
            .collect::<std::collections::BTreeSet<_>>();
        if files.is_empty() {
            Err(SummaryError::UnknownScope)
        } else {
            Ok(files.len())
        }
    }
}

pub(super) fn matches_roles(actual: Option<&[RefRole]>, selected: &[RefRole]) -> bool {
    selected.is_empty()
        || actual.is_some_and(|roles| roles.iter().any(|role| selected.contains(role)))
}

fn role_counts<'a, 'row>(
    rows: impl Iterator<Item = &'row DependencySite<'a>>,
) -> Vec<DependencyRoleCount>
where
    'a: 'row,
{
    let mut counts = BTreeMap::<_, (usize, usize)>::new();
    for row in rows {
        let roles = row.roles.unwrap_or_default();
        let roles = roles
            .iter()
            .enumerate()
            .filter(|(index, role)| !roles[..*index].contains(role))
            .map(|(_, &role)| Some(role))
            .chain(roles.is_empty().then_some(None));
        for role in roles {
            let count = counts.entry(role).or_default();
            count.0 += usize::from(row.site.is_some());
            count.1 += usize::from(row.site.is_none());
        }
    }
    counts
        .into_iter()
        .map(|(role, (references, unlocated))| DependencyRoleCount {
            role,
            references,
            unlocated,
        })
        .collect()
}
