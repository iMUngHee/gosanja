use std::collections::BTreeMap;

use gosanja_schema::snapshot::RefRole;

use crate::PageRequest;
use crate::coverage::relative_to;

use super::super::tree::common_directory;
use super::super::{EdgeReferenceSite, NodeId};
use super::references::directory;
use super::{ItemCounts, ReferenceBasis, Selection, SummaryError, SummaryPage, SummaryView};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MapGrouping {
    /// Direct file and directory children of the selected scope.
    #[default]
    Children,
    /// Complete, uniquely placed policy modules, with remaining paths grouped as children.
    PolicyModules,
    Files,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MapFilter<'a> {
    /// An empty selection keeps references of all roles, including unclassified references.
    pub roles: &'a [RefRole],
    /// Applied to the number of surviving sites for each shown direction.
    pub minimum_references: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MapItemId<'a> {
    File(&'a str),
    Directory(&'a str),
    PolicyModule(&'a str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapItem<'a> {
    pub id: MapItemId<'a>,
    pub counts: ItemCounts,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FilterHidden {
    pub files: usize,
    pub dependencies: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FilterTally {
    pub tests: FilterHidden,
    pub roles: FilterHidden,
    pub minimum_references: FilterHidden,
}

#[derive(Debug)]
pub struct FilteredDependency<'a> {
    pub from: MapItemId<'a>,
    pub to: MapItemId<'a>,
    sites: Vec<EdgeReferenceSite<'a>>,
}

impl<'a> FilteredDependency<'a> {
    /// The number of sites in this direction's filtered evidence list.
    #[must_use]
    pub fn references(&self) -> usize {
        self.sites.len()
    }

    /// Opens the exact observations that contribute to the displayed direction.
    ///
    /// # Errors
    /// Returns an error for an invalid page size.
    pub fn evidence(
        &self,
        request: PageRequest,
    ) -> Result<SummaryPage<EdgeReferenceSite<'a>>, SummaryError> {
        SummaryPage::from_slice(&self.sites, request)
    }
}

#[derive(Debug)]
pub struct FilteredMap<'a> {
    pub basis: ReferenceBasis<'a>,
    pub items: Vec<MapItem<'a>>,
    pub dependencies: Vec<FilteredDependency<'a>>,
    pub hidden: FilterTally,
}

#[derive(Debug, Default)]
struct DirectionSites<'a> {
    after_tests: usize,
    sites: Vec<EdgeReferenceSite<'a>>,
}

impl SummaryView<'_, '_> {
    /// Projects visible items and their internal dependencies using one ordered filter sequence.
    ///
    /// Test-file exclusion precedes any selected role and minimum direction size. Items can remain
    /// visible without dependencies. The counts attribute each hidden direction to its first filter.
    #[must_use]
    pub fn filtered_map(&self, grouping: MapGrouping, filter: MapFilter<'_>) -> FilteredMap<'_> {
        let cards = self.map_cards(grouping);
        let snapshot = self.summary.graph.snapshot;
        let mut items = BTreeMap::<_, ItemCounts>::new();
        let mut hidden = FilterTally::default();
        for (&node, &id) in &cards {
            if self.includes(node) {
                let entry = items.entry(id).or_default();
                entry.files += 1;
                entry.definitions += snapshot
                    .definitions_in_file(self.summary.path(node))
                    .count();
            } else {
                hidden.tests.files += 1;
            }
        }

        let mut directions = BTreeMap::<_, DirectionSites<'_>>::new();
        for pair in &self.summary.pairs {
            let (Some(&from), Some(&to)) = (cards.get(&pair.from), cards.get(&pair.to)) else {
                continue;
            };
            if from == to {
                continue;
            }
            let direction = directions.entry((from, to)).or_default();
            if !self.includes(pair.from) || !self.includes(pair.to) {
                continue;
            }
            for site in pair.evidence(self.summary) {
                direction.after_tests += 1;
                if filter.roles.is_empty()
                    || site
                        .roles
                        .is_some_and(|roles| roles.iter().any(|role| filter.roles.contains(role)))
                {
                    direction.sites.push(site);
                }
            }
        }

        let dependencies = directions
            .into_iter()
            .filter_map(|((from, to), mut direction)| {
                if direction.after_tests == 0 {
                    hidden.tests.dependencies += 1;
                } else if direction.sites.is_empty() {
                    hidden.roles.dependencies += 1;
                } else if direction.sites.len() < filter.minimum_references {
                    hidden.minimum_references.dependencies += 1;
                } else {
                    direction.sites.sort();
                    return Some(FilteredDependency {
                        from,
                        to,
                        sites: direction.sites,
                    });
                }
                None
            })
            .collect();

        FilteredMap {
            basis: self.basis(),
            items: items
                .into_iter()
                .map(|(id, counts)| MapItem { id, counts })
                .collect(),
            dependencies,
            hidden,
        }
    }

    fn map_cards(&self, grouping: MapGrouping) -> BTreeMap<NodeId, MapItemId<'_>> {
        let base = match &self.selection {
            Selection::Snapshot | Selection::Cycle => ".",
            Selection::Directory(path) => path,
            Selection::PolicyModule(_) => {
                let mut dirs = self
                    .members
                    .iter()
                    .map(|&node| directory(self.summary.path(node)));
                dirs.next()
                    .map_or(".", |first| dirs.fold(first, common_directory))
            }
        };
        let mut modules = BTreeMap::new();
        if grouping == MapGrouping::PolicyModules && self.selection != Selection::Cycle {
            for (name, module) in &self.summary.modules {
                if !module.files.is_subset(&self.members) {
                    continue;
                }
                for &node in &module.files {
                    modules
                        .entry(node)
                        .and_modify(|group| *group = None)
                        .or_insert(Some(name.as_str()));
                }
            }
        }
        self.members
            .iter()
            .map(|&node| {
                let path = self.summary.path(node);
                let id = if grouping == MapGrouping::Files || self.selection == Selection::Cycle {
                    MapItemId::File(path)
                } else if let Some(Some(module)) = modules.get(&node) {
                    MapItemId::PolicyModule(module)
                } else {
                    relative_to(path, base)
                        .and_then(|relative| {
                            relative
                                .find('/')
                                .map(|end| &path[..path.len() - relative.len() + end])
                        })
                        .map_or(MapItemId::File(path), MapItemId::Directory)
                };
                (node, id)
            })
            .collect()
    }
}
