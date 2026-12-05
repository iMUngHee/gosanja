use std::collections::BTreeMap;

use gosanja_schema::position::Site;

use crate::{Direction, PageRequest};

use super::super::{StructureError, TestView};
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
}

#[derive(Debug)]
pub struct DependencyGroup<'a> {
    pub item: DependencyItem<'a>,
    pub references: usize,
    pub unlocated: usize,
    sites: &'a [DependencySite<'a>],
}

impl<'a> DependencyGroup<'a> {
    /// Lists the group's observations under its originating selection and filter.
    ///
    /// # Errors
    /// Returns an error for an invalid page size.
    pub fn evidence(
        &self,
        request: PageRequest,
    ) -> Result<SummaryPage<DependencySite<'a>>, SummaryError> {
        let total = self.sites.len();
        let (range, next_offset) =
            crate::query::page_window(total, request).map_err(SummaryError::Query)?;
        let items = self.sites[range].to_vec();
        Ok(SummaryPage {
            items,
            total,
            next_offset,
        })
    }
}

#[derive(Debug)]
pub struct Dependencies<'a> {
    pub references: usize,
    pub unlocated: usize,
    groups: BTreeMap<DependencyItem<'a>, Vec<DependencySite<'a>>>,
}

impl Dependencies<'_> {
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
                self.definition_file(key)?;
                Ok(ItemCounts {
                    files: 1,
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
        let mut result = Dependencies {
            references: 0,
            unlocated: 0,
            groups: BTreeMap::new(),
        };
        let mut push = |row: DependencySite<'a>, placed_target| {
            let item = match grouping {
                DependencyGrouping::DependingFile => {
                    DependencyItem::DependingFile(row.site.map(Site::file))
                }
                DependencyGrouping::ReferencedDefinition if placed_target => {
                    DependencyItem::ReferencedDefinition(row.to)
                }
                DependencyGrouping::ReferencedDefinition => DependencyItem::UnplacedTarget(row.to),
            };
            result.references += usize::from(row.site.is_some());
            result.unlocated += usize::from(row.site.is_none());
            result.groups.entry(item).or_default().push(row);
        };
        if let DependencySelection::Definition(key) = selection {
            self.definition_file(key)?;
            let graph = &self.summary.graph;
            let neighbors = graph
                .definition_neighbors(key, direction, TestView::Include)
                .map_err(SummaryError::Projection)?;
            for row in neighbors.observations() {
                let target = graph
                    .snapshot
                    .entity_index(row.to)
                    .and_then(|id| graph.snapshot.tables.entities[id].def.as_ref());
                let source = row.site.and_then(|site| self.summary.node(site.file()));
                let target = target.and_then(|def| self.summary.node(&def.file));
                if source
                    .into_iter()
                    .chain(target)
                    .all(|node| self.includes(node))
                {
                    push(
                        DependencySite {
                            site: row.site,
                            from: row.from,
                            to: row.to,
                            provenance: row.provenance,
                        },
                        target.is_some(),
                    );
                }
            }
        } else {
            let file = if let DependencySelection::File(path) = selection {
                Some(
                    self.summary
                        .node(path)
                        .filter(|node| self.members.contains(node))
                        .ok_or(SummaryError::UnknownScope)?,
                )
            } else {
                None
            };
            let selected =
                |node| file.map_or_else(|| self.members.contains(&node), |file| file == node);
            for pair in self.shown_pairs() {
                let (inside, outside) = match direction {
                    Direction::Incoming => (pair.to, pair.from),
                    Direction::Outgoing => (pair.from, pair.to),
                };
                if selected(inside) && !selected(outside) {
                    for row in pair.evidence(self.summary) {
                        push(
                            DependencySite {
                                site: Some(row.site.site),
                                from: row.from,
                                to: row.to,
                                provenance: row.provenance,
                            },
                            true,
                        );
                    }
                }
            }
        }
        for group in result.groups.values_mut() {
            group.sort();
        }
        Ok(result)
    }

    fn definition_file(&self, key: &str) -> Result<&'a str, SummaryError> {
        let snapshot = self.summary.graph.snapshot;
        let definition = snapshot
            .entity_index(key)
            .and_then(|id| snapshot.tables.entities[id].def.as_ref())
            .ok_or(SummaryError::Projection(StructureError::UnknownDefinition))?;
        self.contains(&definition.file)
            .then_some(definition.file.as_str())
            .ok_or(SummaryError::UnknownScope)
    }
}
