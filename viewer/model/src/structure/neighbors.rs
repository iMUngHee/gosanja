use std::collections::BTreeMap;

use gosanja_schema::position::Site;
use gosanja_schema::snapshot::{RefRole, Rel, Role};

use crate::query::page_window;
use crate::{Direction, PageRequest, SnapshotModel};

use super::{DefinitionLocation, SelectionCount, StructureError, StructureModel, TestView};

/// A recorded neighbor after lifting its member references to their containing definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefinitionNeighbor<'a> {
    pub key: &'a str,
    pub name: &'a str,
    pub location: Option<DefinitionLocation<'a>>,
    pub relations: SelectionCount,
    pub sites: SelectionCount,
}

/// The original ends and provenance of a reference observation.
/// A row without a recorded site has one evidence item with no position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct NeighborEvidence<'a> {
    pub site: Option<&'a Site>,
    pub from: &'a str,
    pub to: &'a str,
    pub provenance: &'a str,
    pub test: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct DefinitionNeighborPage<'a> {
    pub items: Vec<DefinitionNeighbor<'a>>,
    pub relations: SelectionCount,
    pub sites: SelectionCount,
    pub next_offset: Option<usize>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct NeighborEvidencePage<'a> {
    pub items: Vec<NeighborEvidence<'a>>,
    pub relations: SelectionCount,
    pub sites: SelectionCount,
    pub next_offset: Option<usize>,
}

/// An immutable neighborhood whose detail rows use the same filters as its summary.
#[derive(Debug)]
pub struct DefinitionNeighbors<'a> {
    neighbors: BTreeMap<&'a str, Neighbor<'a>>,
}

#[derive(Debug)]
struct Neighbor<'a> {
    item: DefinitionNeighbor<'a>,
    evidence: Vec<Observation<'a>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Observation<'a> {
    pub evidence: NeighborEvidence<'a>,
    pub roles: Option<&'a [RefRole]>,
}

impl<'a> DefinitionNeighbors<'a> {
    pub(super) fn observations(&self) -> impl Iterator<Item = Observation<'a>> + '_ {
        self.neighbors
            .values()
            .flat_map(|neighbor| neighbor.evidence.iter().copied())
    }

    /// Pages neighbors by decreasing site count and then definition key.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid page size.
    pub fn page(&self, request: PageRequest) -> Result<DefinitionNeighborPage<'a>, StructureError> {
        let mut relations = SelectionCount::default();
        let mut sites = SelectionCount::default();
        let mut items = Vec::new();
        for neighbor in self.neighbors.values() {
            relations.add(neighbor.item.relations);
            sites.add(neighbor.item.sites);
            if neighbor.item.relations.shown > 0 {
                items.push(neighbor.item);
            }
        }
        items.sort_unstable_by_key(|item| (std::cmp::Reverse(item.sites.shown), item.key));
        let (range, next_offset) =
            page_window(items.len(), request).map_err(|_| StructureError::InvalidLimit)?;
        Ok(DefinitionNeighborPage {
            items: items[range].to_vec(),
            relations,
            sites,
            next_offset,
        })
    }

    /// Pages the original reference observations that contributed to a neighbor.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown neighbor key or invalid page size.
    pub fn evidence(
        &self,
        key: &str,
        request: PageRequest,
    ) -> Result<NeighborEvidencePage<'a>, StructureError> {
        let neighbor = self
            .neighbors
            .get(key)
            .ok_or(StructureError::UnknownNeighbor)?;
        let (range, next_offset) = page_window(neighbor.evidence.len(), request)
            .map_err(|_| StructureError::InvalidLimit)?;
        Ok(NeighborEvidencePage {
            items: neighbor.evidence[range]
                .iter()
                .map(|row| row.evidence)
                .collect(),
            relations: neighbor.item.relations,
            sites: neighbor.item.sites,
            next_offset,
        })
    }
}

impl StructureModel<'_> {
    /// Projects a definition and its owned members onto their reference neighbors.
    ///
    /// The query retains all sites and counts reference rows independently. A classified test
    /// relation disappears only when the selected filter hides all of its observations.
    ///
    /// # Errors
    ///
    /// Returns an error when the selected key has neither a definition nor declarations.
    pub fn definition_neighbors(
        &self,
        key: &str,
        direction: Direction,
        tests: TestView,
    ) -> Result<DefinitionNeighbors<'_>, StructureError> {
        let snapshot = self.snapshot;
        let root = snapshot
            .entity_index(key)
            .filter(|&id| {
                let row = &snapshot.tables.entities[id];
                row.def.is_some() || row.decls.is_some()
            })
            .ok_or(StructureError::UnknownDefinition)?;
        let tests_by_location = self.evidence.get_or_init(|| {
            crate::snapshot_evidence::SnapshotEvidence::new(snapshot, &self.data.test_paths)
        });
        let mut neighbors = BTreeMap::new();
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            let links = &snapshot.entities[id];
            pending.extend(
                links
                    .children
                    .iter()
                    .copied()
                    .filter(|&child| member_owner(snapshot, child) == root),
            );
            let ids = match direction {
                Direction::Incoming => &links.incoming,
                Direction::Outgoing => &links.outgoing,
            };
            for &id in ids {
                let row = &snapshot.relations[id];
                if row.rel != Rel::Ref {
                    continue;
                }
                let other = match direction {
                    Direction::Incoming => row.from,
                    Direction::Outgoing => row.to,
                } as usize;
                let (key, name, location) = endpoint(snapshot, member_owner(snapshot, other));
                let group = neighbors.entry(key).or_insert_with(|| Neighbor {
                    item: DefinitionNeighbor {
                        key,
                        name,
                        location,
                        relations: SelectionCount::default(),
                        sites: SelectionCount::default(),
                    },
                    evidence: Vec::new(),
                });
                let endpoint_test = tests_by_location.relation_endpoints_are_test(row);
                let from = snapshot.tables.entities[row.from as usize].key.as_str();
                let (to, _, _) = endpoint(snapshot, row.to as usize);
                let evidence = |site, test| Observation {
                    evidence: NeighborEvidence {
                        site,
                        from,
                        to,
                        provenance: &row.src,
                        test,
                    },
                    roles: row.roles.as_deref(),
                };
                let sites = row.sites.as_deref().unwrap_or_default();
                let mut visible = false;
                for site in sites {
                    let test = endpoint_test
                        || tests_by_location
                            .site_is_test(site.file(), Some(site.range().start().0));
                    let shown = tests.accepts(test);
                    group.item.sites.add(observation(shown));
                    if shown {
                        group.evidence.push(evidence(Some(site), test));
                        visible = true;
                    }
                }
                if sites.is_empty() && tests.accepts(endpoint_test) {
                    visible = true;
                    group.evidence.push(evidence(None, endpoint_test));
                }
                group.item.relations.add(observation(visible));
            }
        }
        for group in neighbors.values_mut() {
            group.evidence.sort_unstable();
        }
        Ok(DefinitionNeighbors { neighbors })
    }
}

fn observation(shown: bool) -> SelectionCount {
    SelectionCount {
        shown: usize::from(shown),
        hidden: usize::from(!shown),
    }
}

fn endpoint(snapshot: &SnapshotModel, id: usize) -> (&str, &str, Option<DefinitionLocation<'_>>) {
    if let Some(entity) = snapshot.tables.entities.get(id) {
        let location = entity.def.as_ref().map(DefinitionLocation::from);
        (&entity.key, &entity.name, location)
    } else {
        // Validated relationship indexes place external symbols after the local entity table.
        let external = &snapshot.tables.externals[id - snapshot.tables.entities.len()];
        (&external.key, &external.symbol, None)
    }
}

fn member_owner(snapshot: &SnapshotModel, id: usize) -> usize {
    let mut current = id;
    while let Some(row) = snapshot.tables.entities.get(current) {
        if row.role != Some(Role::Member) {
            return if row.def.is_some() { current } else { id };
        }
        if row.group || row.r#virtual || row.member_of.is_some() {
            break;
        }
        let Some(parent) = snapshot.entities[current].parent else {
            break;
        };
        current = parent;
    }
    id
}
