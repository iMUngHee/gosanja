//! Neighbours of a selection grouped by the part of the program that holds them.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use gosanja_schema::snapshot::RefRole;

use crate::Direction;

use super::super::NodeId;
use super::references::directory;
use super::{
    Dependencies, DependencyGrouping, DependencySelection, DependencySite, MapItemId, Selection,
    Summary, SummaryError, SummaryView,
};

/// What passes between a selection and one part outside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartRelation<'a> {
    pub part: MapItemId<'a>,
    pub references: usize,
    /// Keys of the referenced definitions with their sites, most referenced first.
    pub definitions: Vec<(&'a str, usize)>,
}

impl Summary<'_> {
    /// The declared module that alone owns a file, or the folder that holds it.
    fn part(&self, node: NodeId) -> MapItemId<'_> {
        let mut owners = self
            .modules
            .iter()
            .filter(|(_, module)| module.files.contains(&node));
        match (owners.next(), owners.next()) {
            (Some((name, _)), None) => MapItemId::PolicyModule(name),
            _ => MapItemId::Directory(directory(self.path(node))),
        }
    }
}

impl<'a> SummaryView<'a, '_> {
    /// The part that holds the selection: a module when one owns all of it, or its folder.
    ///
    /// The whole snapshot, a cycle and a definition have none.
    ///
    /// # Errors
    /// Returns an error if the selected file is outside the scope.
    pub fn home(
        &self,
        selection: DependencySelection<'_>,
    ) -> Result<Option<MapItemId<'a>>, SummaryError> {
        match selection {
            DependencySelection::File(path) => {
                let node = self.member(path)?;
                Ok(Some(self.summary.part(node)))
            }
            DependencySelection::Definition(_) => Ok(None),
            DependencySelection::Scope => Ok(match &self.selection {
                Selection::Snapshot | Selection::Cycle => None,
                Selection::PolicyModule(name) => self
                    .summary
                    .modules
                    .get_key_value(name)
                    .map(|(name, _)| MapItemId::PolicyModule(name)),
                Selection::Directory(path) => {
                    let mut parts = self.members.iter().map(|&node| self.summary.part(node));
                    let first = parts.next();
                    first
                        .filter(|first| matches!(first, MapItemId::PolicyModule(_)))
                        .filter(|first| parts.all(|part| part == *first))
                        .or_else(|| self.folder(path).map(MapItemId::Directory))
                }
            }),
        }
    }

    /// Groups references across the selection's boundary by the part on the other side.
    ///
    /// A neighbour in the selection's own part is told apart by its folder, and for a selected
    /// file by its file. Those come after the other parts, unless the folder also holds files
    /// outside the home. Within each, the parts with the most referenced definitions come first.
    ///
    /// # Errors
    /// Returns an error if the selected file is outside the scope, or for a definition.
    pub fn part_relations(
        &self,
        selection: DependencySelection<'_>,
        direction: Direction,
        roles: &[RefRole],
    ) -> Result<Vec<PartRelation<'a>>, SummaryError> {
        let mut parts = BTreeMap::<_, (bool, BTreeMap<&str, usize>)>::new();
        self.visit_parts(selection, direction, roles, |(within_home, part), row| {
            let (near, definitions) = parts.entry(part).or_insert((true, BTreeMap::new()));
            // The home module and files no module owns can share one folder.
            *near &= within_home;
            *definitions.entry(row.to).or_default() += 1;
        })?;
        let mut rows: Vec<_> = parts
            .into_iter()
            .map(|(part, (within_home, definitions))| {
                let mut definitions: Vec<_> = definitions.into_iter().collect();
                definitions.sort_by_key(|&(_, references)| Reverse(references));
                let references = definitions.iter().map(|(_, references)| references).sum();
                let row = PartRelation {
                    part,
                    references,
                    definitions,
                };
                (within_home, row)
            })
            .collect();
        rows.sort_by_key(|(within_home, row)| {
            let size = (row.definitions.len(), row.references);
            (*within_home, Reverse(size))
        });
        Ok(rows.into_iter().map(|(_, row)| row).collect())
    }

    /// Opens the references that [`Self::part_relations`] counts for one part.
    ///
    /// # Errors
    /// Returns an error if the selected file is outside the scope, or for a definition.
    pub fn part_dependencies(
        &self,
        selection: DependencySelection<'_>,
        direction: Direction,
        part: MapItemId<'_>,
        grouping: DependencyGrouping,
        roles: &[RefRole],
    ) -> Result<Dependencies<'a>, SummaryError> {
        let mut result = Dependencies::default();
        self.visit_parts(selection, direction, roles, |(_, found), row| {
            if found == part {
                result.push(row, grouping);
            }
        })?;
        result.sort_groups();
        Ok(result)
    }

    /// Passes each crossing reference with the part outside and whether the home holds it too.
    fn visit_parts(
        &self,
        selection: DependencySelection<'_>,
        direction: Direction,
        roles: &[RefRole],
        mut visit: impl FnMut((bool, MapItemId<'a>), DependencySite<'a>),
    ) -> Result<(), SummaryError> {
        let home = self.home(selection)?;
        let file = match selection {
            DependencySelection::Scope => None,
            DependencySelection::File(path) => Some(self.member(path)?),
            DependencySelection::Definition(_) => return Err(SummaryError::UnknownScope),
        };
        let mut parts = BTreeMap::new();
        for (outside, row) in self.crossing_sites(file, direction, roles) {
            let part = *parts.entry(outside).or_insert_with(|| {
                let part = self.summary.part(outside);
                let path = self.summary.path(outside);
                if Some(part) != home {
                    (false, part)
                } else if file.is_some() {
                    (true, MapItemId::File(path))
                } else {
                    (true, MapItemId::Directory(directory(path)))
                }
            });
            visit(part, row);
        }
        Ok(())
    }

    /// The recorded spelling of a selected folder, which outlives this view.
    fn folder(&self, path: &str) -> Option<&'a str> {
        if path == "." {
            return Some(".");
        }
        let first = self.members.first()?;
        self.summary.path(*first).get(..path.len())
    }
}
