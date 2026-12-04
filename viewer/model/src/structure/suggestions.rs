use std::collections::BTreeMap;

use gosanja_schema::snapshot::Role;

use crate::query::page_window;
use crate::{PageRequest, SnapshotModel};

use super::{DefinitionLocation, StructureError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupingAnchor<'a> {
    pub key: &'a str,
    pub name: &'a str,
    pub definition: DefinitionLocation<'a>,
}

/// A definition and its direct container children with uniquely attributable files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupingSuggestion<'a> {
    pub owner: GroupingAnchor<'a>,
    pub members: Vec<GroupingAnchor<'a>>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct GroupingSuggestionPage<'a> {
    pub items: Vec<GroupingSuggestion<'a>>,
    pub next_offset: Option<usize>,
}

impl SnapshotModel {
    /// Pages group suggestions supported by recorded definition and parent relationships.
    ///
    /// Each member names a direct child container definition in a different file.
    /// The caller can turn the recorded paths into explicit module rules.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid page size.
    pub fn grouping_suggestions(
        &self,
        request: PageRequest,
    ) -> Result<GroupingSuggestionPage<'_>, StructureError> {
        let mut owners = BTreeMap::new();
        for &id in &self.order.entities {
            let Some(owner) = anchor(self, id) else {
                continue;
            };
            let file = owner.definition.file;
            if self.ancestors(id).any(|parent| {
                anchor(self, parent).is_some_and(|parent| parent.definition.file == file)
            }) {
                continue;
            }
            owners
                .entry(file)
                .and_modify(|owner| *owner = None)
                .or_insert(Some(id));
        }
        owners.retain(|file, owner| {
            owner.is_some_and(|owner| {
                self.file_index(file).is_some_and(|file| {
                    self.files[file].entities.iter().all(|&entity| {
                        self.tables.entities[entity].def.is_none()
                            || entity == owner
                            || self.ancestors(entity).any(|parent| parent == owner)
                    })
                })
            })
        });

        let mut suggestions = Vec::new();
        let mut claims = BTreeMap::<&str, usize>::new();
        for &id in &self.order.entities {
            let Some(owner) = anchor(self, id) else {
                continue;
            };
            if owners.get(owner.definition.file) != Some(&Some(id)) {
                continue;
            }
            let members = self.entities[id]
                .children
                .iter()
                .copied()
                .filter(|&child| self.tables.entities[child].role == Some(Role::Container))
                .map(|child| {
                    anchor(self, child).and_then(|anchor| {
                        let file = anchor.definition.file;
                        if file == owner.definition.file {
                            Some(None)
                        } else {
                            (owners.get(file) == Some(&Some(child))).then_some(Some(anchor))
                        }
                    })
                })
                .collect::<Option<Vec<_>>>();
            let Some(members) = members else { continue };
            let mut members: Vec<_> = members.into_iter().flatten().collect();
            if members.is_empty() {
                continue;
            }
            members.sort_unstable_by_key(|member| member.key);
            for anchor in std::iter::once(&owner).chain(&members) {
                *claims.entry(anchor.definition.file).or_default() += 1;
            }
            suggestions.push(GroupingSuggestion { owner, members });
        }
        suggestions.retain(|suggestion| {
            std::iter::once(&suggestion.owner)
                .chain(&suggestion.members)
                .all(|anchor| claims[anchor.definition.file] == 1)
        });
        let (range, next_offset) =
            page_window(suggestions.len(), request).map_err(|_| StructureError::InvalidLimit)?;
        Ok(GroupingSuggestionPage {
            items: suggestions.drain(range).collect(),
            next_offset,
        })
    }

    fn ancestors(&self, id: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.entities[id].parent, |&id| self.entities[id].parent)
    }
}

fn anchor(snapshot: &SnapshotModel, id: usize) -> Option<GroupingAnchor<'_>> {
    let row = &snapshot.tables.entities[id];
    if row.role != Some(Role::Container) || row.member_of.is_some() {
        return None;
    }
    let definition = row.def.as_ref()?;
    Some(GroupingAnchor {
        key: &row.key,
        name: &row.name,
        definition: DefinitionLocation::from(definition),
    })
}
