use std::collections::{BTreeMap, BTreeSet};

use gosanja_schema::position::Site;
use gosanja_schema::snapshot::{EntityRow, ExternalRow, RefRole, Rel};
use sha2::{Digest, Sha256};

use crate::snapshot_evidence::SnapshotEvidence;
use crate::{Direction, PageRequest, SnapshotModel};

use super::dependencies::matches_roles;
use super::{MapFilter, ReferenceBasis, ReferenceFilter, SummaryError, SummaryPage, SummaryView};

/// A full SHA-256 digest of a recorded key in unpadded URL-safe Base64.
#[must_use]
pub fn definition_identity(key: &str) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let digit = |index: u8| char::from(ALPHABET[usize::from(index)]);
    let mut identity = String::with_capacity(45);
    identity.push_str("d:");
    for chunk in Sha256::digest(key.as_bytes()).chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or_default();
        identity.push(digit(first >> 2));
        identity.push(digit((first & 3) << 4 | second >> 4));
        if chunk.len() >= 2 {
            let third = chunk.get(2).copied().unwrap_or_default();
            identity.push(digit((second & 15) << 2 | third >> 6));
            if chunk.len() == 3 {
                identity.push(digit(third & 63));
            }
        }
    }
    identity
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DefinitionMapView<'a> {
    #[default]
    Whole,
    Focused {
        anchor: &'a str,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DefinitionExpansion<'a> {
    /// Fold data types. Other containers start open.
    #[default]
    Default,
    /// Complete set of closed groups. An empty set keeps all groups open.
    Collapsed(&'a [&'a str]),
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DefinitionMapQuery<'a> {
    pub view: DefinitionMapView<'a>,
    pub expansion: DefinitionExpansion<'a>,
    pub filter: MapFilter<'a>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefinitionEndpoint<'a> {
    Entity(&'a EntityRow),
    External(&'a ExternalRow),
}

impl<'a> DefinitionEndpoint<'a> {
    #[must_use]
    pub fn key(self) -> &'a str {
        match self {
            Self::Entity(row) => &row.key,
            Self::External(row) => &row.key,
        }
    }
}

/// One original pair and location, with the roles and provenance of surviving rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefinitionReference<'a> {
    pub from: DefinitionEndpoint<'a>,
    pub to: DefinitionEndpoint<'a>,
    pub site: Option<&'a Site>,
    pub roles: BTreeSet<RefRole>,
    pub provenance: BTreeSet<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefinitionMapItem<'a> {
    pub definition: &'a EntityRow,
    /// Closest placed ancestor in this file.
    pub parent: Option<&'a str>,
    pub collapsed: bool,
    pub hidden_members: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DefinitionTestImpact {
    pub definitions: usize,
    pub files: usize,
    pub dependencies: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DefinitionFilterImpact {
    pub tests: DefinitionTestImpact,
    pub role_dependencies: usize,
    pub minimum_dependencies: usize,
}

#[derive(Debug)]
pub struct DefinitionDirection<'a> {
    pub from: &'a str,
    pub to: &'a str,
    sites: Vec<usize>,
}

impl DefinitionDirection<'_> {
    #[must_use]
    pub fn references(&self) -> usize {
        self.sites.len()
    }
}

#[derive(Debug)]
pub struct DefinitionMap<'a> {
    pub file: &'a str,
    pub file_hidden: bool,
    pub basis: ReferenceBasis<'a>,
    pub definition_count: usize,
    pub gap_count: usize,
    /// Local definitions remaining after the test filter, before folding or focus.
    pub outline: Vec<DefinitionMapItem<'a>>,
    pub items: Vec<DefinitionMapItem<'a>>,
    pub directions: Vec<DefinitionDirection<'a>>,
    pub filter_impact: DefinitionFilterImpact,
    direction_basis: [BTreeSet<Pair<'a>>; 3],
    references: Vec<DefinitionReference<'a>>,
    inside_groups: BTreeMap<&'a str, Vec<usize>>,
}

impl<'a> DefinitionMap<'a> {
    /// Counts lines removed by tests and roles when a presentation groups
    /// several exact directions onto one pair of visible items.
    #[must_use]
    pub fn dependency_filter_impact<T: Ord>(
        &self,
        project: impl Fn((&str, &str)) -> T,
    ) -> [usize; 2] {
        let [all, after_tests, after_roles] = self.direction_basis.each_ref().map(|pairs| {
            pairs
                .iter()
                .copied()
                .map(&project)
                .collect::<BTreeSet<_>>()
                .len()
        });
        [all - after_tests, after_tests - after_roles]
    }

    /// All retained located sites of a drawn direction, in evidence order.
    pub fn direction_sites<'map>(
        &'map self,
        direction: &'map DefinitionDirection<'a>,
    ) -> impl Iterator<Item = &'map DefinitionReference<'a>> + 'map {
        direction.sites.iter().map(|&index| &self.references[index])
    }

    /// All retained located sites contained in a single folded group.
    pub fn group_sites(&self, key: &str) -> impl Iterator<Item = &DefinitionReference<'a>> {
        self.inside_groups
            .get(key)
            .into_iter()
            .flatten()
            .map(|&index| &self.references[index])
    }

    /// The exact incoming or outgoing observations, independent of the line minimum
    /// and folding. Unplaced endpoints and unlocated evidence remain identifiable.
    pub fn neighbors<'map>(
        &'map self,
        key: &'map str,
        direction: Direction,
    ) -> impl Iterator<Item = &'map DefinitionReference<'a>> + 'map {
        self.references.iter().filter(move |reference| {
            let endpoint = match direction {
                Direction::Incoming => reference.to,
                Direction::Outgoing => reference.from,
            };
            endpoint.key() == key
        })
    }

    /// The located sites contributing to an active visible line.
    ///
    /// # Errors
    /// Returns an error for an unknown visible direction or invalid page size.
    pub fn direction_evidence(
        &self,
        from: &str,
        to: &str,
        request: PageRequest,
    ) -> Result<SummaryPage<&DefinitionReference<'a>>, SummaryError> {
        let index = self
            .directions
            .binary_search_by(|row| (row.from, row.to).cmp(&(from, to)))
            .map_err(|_| SummaryError::UnknownScope)?;
        self.page(&self.directions[index].sites, request)
    }

    /// Located observations whose endpoints folded into the same visible group.
    ///
    /// # Errors
    /// Returns an error for an invalid page size.
    pub fn group_evidence(
        &self,
        key: &str,
        request: PageRequest,
    ) -> Result<SummaryPage<&DefinitionReference<'a>>, SummaryError> {
        self.page(
            self.inside_groups.get(key).map_or(&[], Vec::as_slice),
            request,
        )
    }

    fn page(
        &self,
        sites: &[usize],
        request: PageRequest,
    ) -> Result<SummaryPage<&DefinitionReference<'a>>, SummaryError> {
        let page = SummaryPage::from_slice(sites, request)?;
        Ok(SummaryPage {
            items: page
                .items
                .into_iter()
                .map(|index| &self.references[index])
                .collect(),
            total: page.total,
            next_offset: page.next_offset,
        })
    }
}

struct DefinitionTests<'a> {
    snapshot: Option<&'a SnapshotEvidence<'a>>,
    policy_paths: BTreeSet<&'a str>,
}

impl DefinitionTests<'_> {
    fn hides_file(&self, path: &str) -> bool {
        self.policy_paths.contains(path)
            || self
                .snapshot
                .as_ref()
                .is_some_and(|tests| tests.site_is_test(path, None))
    }

    fn hides_entity(&self, model: &SnapshotModel, id: usize) -> bool {
        let Some(row) = model.tables.entities.get(id) else {
            return false;
        };
        self.snapshot
            .as_ref()
            .is_some_and(|tests| tests.entities[id].is_some())
            || row
                .def
                .as_ref()
                .is_some_and(|def| self.policy_paths.contains(def.file.as_str()))
            || row.decls.as_ref().is_some_and(|decls| {
                !decls.is_empty()
                    && decls
                        .iter()
                        .all(|decl| self.policy_paths.contains(decl.file.as_str()))
            })
    }

    fn hides_site(&self, site: &Site) -> bool {
        self.policy_paths.contains(site.file())
            || self
                .snapshot
                .as_ref()
                .is_some_and(|tests| tests.site_is_test(site.file(), Some(site.range().start().0)))
    }
}

/// Local parent lookup skips virtual or unplaced ancestors. Those rows remain
/// exact endpoints in evidence and never gain a diagram item through containment.
fn placed_parents(model: &SnapshotModel, file: &str, ids: &[usize]) -> BTreeMap<usize, usize> {
    ids.iter()
        .filter_map(|&id| {
            let mut parent = model.entities[id].parent;
            while let Some(candidate) = parent {
                let row = &model.tables.entities[candidate];
                if row.def.as_ref().is_some_and(|def| def.file == file) {
                    return Some((id, candidate));
                }
                parent = model.entities[candidate].parent;
            }
            None
        })
        .collect()
}

fn folded_definition(row: &EntityRow, expansion: DefinitionExpansion<'_>) -> bool {
    match expansion {
        DefinitionExpansion::Default => row
            .kind
            .as_deref()
            .and_then(|kind| kind.split_once(':'))
            .is_some_and(|(_, kind)| matches!(kind, "struct" | "enum" | "union")),
        DefinitionExpansion::Collapsed(keys) => keys.contains(&row.key.as_str()),
    }
}

type Pair<'a> = (&'a str, &'a str);

#[derive(Default)]
struct Observations<'a> {
    references: BTreeMap<(Pair<'a>, Option<&'a Site>), DefinitionReference<'a>>,
    all_pairs: BTreeSet<Pair<'a>>,
    after_tests: BTreeSet<Pair<'a>>,
    after_roles: BTreeSet<Pair<'a>>,
    peer_tests: BTreeSet<&'a str>,
    peer_test_files: BTreeSet<&'a str>,
}

struct Projection<'a> {
    model: &'a SnapshotModel,
    file: &'a str,
    anchor: Option<usize>,
    tests: DefinitionTests<'a>,
    parents: BTreeMap<usize, usize>,
    folded: BTreeSet<usize>,
}

impl<'a> Projection<'a> {
    fn key(&self, id: usize) -> &'a str {
        &self.model.tables.entities[id].key
    }

    fn visible_id(&self, id: usize) -> usize {
        let mut visible = id;
        let mut parent = self.parents.get(&id);
        while let Some(&id) = parent {
            if self.folded.contains(&id) {
                visible = id;
            }
            parent = self.parents.get(&id);
        }
        visible
    }

    fn endpoint(&self, id: usize) -> DefinitionEndpoint<'a> {
        self.model.tables.entities.get(id).map_or_else(
            || {
                DefinitionEndpoint::External(
                    &self.model.tables.externals[id - self.model.entities.len()],
                )
            },
            DefinitionEndpoint::Entity,
        )
    }

    fn placed(&self, id: usize) -> bool {
        self.model
            .tables
            .entities
            .get(id)
            .and_then(|row| row.def.as_ref())
            .is_some_and(|def| self.anchor.is_some() || def.file == self.file)
    }

    fn drawn_pair(&self, from: usize, to: usize) -> Option<Pair<'a>> {
        if !self.placed(from) || !self.placed(to) {
            return None;
        }
        let visible = (self.visible_id(from), self.visible_id(to));
        (visible.0 != visible.1 || (from, to) == visible)
            .then(|| (self.key(visible.0), self.key(visible.1)))
    }

    fn item(&self, id: usize, hidden_members: usize) -> DefinitionMapItem<'a> {
        DefinitionMapItem {
            definition: &self.model.tables.entities[id],
            parent: self.parents.get(&id).map(|&parent| self.key(parent)),
            collapsed: self.folded.contains(&id),
            hidden_members,
        }
    }

    fn observations(&self, ids: &[usize], roles: &[RefRole]) -> Observations<'a> {
        let adjacent = |&id: &usize| {
            let links = &self.model.entities[id];
            links.incoming.iter().chain(&links.outgoing).copied()
        };
        let relations: BTreeSet<_> = ids.iter().flat_map(adjacent).collect();
        let mut output = Observations::default();
        for index in relations {
            let row = &self.model.relations[index];
            if row.rel != Rel::Ref {
                continue;
            }
            let (from, to) = (row.from as usize, row.to as usize);
            let in_scene = self
                .anchor
                .is_none_or(|anchor| from == anchor || to == anchor);
            let drawn = in_scene.then(|| self.drawn_pair(from, to)).flatten();
            let ends = (self.endpoint(from), self.endpoint(to));
            let keys = (ends.0.key(), ends.1.key());
            let endpoints_hidden = [from, to].map(|id| self.tests.hides_entity(self.model, id));
            if in_scene && self.anchor.is_some() {
                for (endpoint, hidden) in
                    [(ends.0, endpoints_hidden[0]), (ends.1, endpoints_hidden[1])]
                {
                    if let DefinitionEndpoint::Entity(entity) = endpoint
                        && let Some(def) = &entity.def
                        && def.file != self.file
                        && hidden
                    {
                        output.peer_tests.insert(&entity.key);
                        if self.tests.hides_file(&def.file) {
                            output.peer_test_files.insert(&def.file);
                        }
                    }
                }
            }
            let row_roles = row.roles.as_deref();
            let role_matched = matches_roles(row_roles, roles);
            let sites = row.sites.as_deref().unwrap_or_default();
            for site in sites
                .iter()
                .map(Some)
                .chain(sites.is_empty().then_some(None))
            {
                let passes_tests = !endpoints_hidden.contains(&true)
                    && site.is_none_or(|site| !self.tests.hides_site(site));
                if let (Some(pair), Some(_)) = (drawn, site) {
                    output.all_pairs.insert(pair);
                    if passes_tests {
                        output.after_tests.insert(pair);
                        if role_matched {
                            output.after_roles.insert(pair);
                        }
                    }
                }
                if passes_tests && role_matched {
                    let entry = output.references.entry((keys, site)).or_insert_with(|| {
                        DefinitionReference {
                            from: ends.0,
                            to: ends.1,
                            site,
                            roles: BTreeSet::new(),
                            provenance: BTreeSet::new(),
                        }
                    });
                    entry.roles.extend(row_roles.unwrap_or_default());
                    entry.provenance.insert(&row.src);
                }
            }
        }
        output
    }

    fn assemble(
        &self,
        ids: &[usize],
        observations: Observations<'a>,
        minimum: usize,
        basis: ReferenceBasis<'a>,
    ) -> DefinitionMap<'a> {
        let mut seen = BTreeSet::new();
        let mut directions: BTreeMap<_, Vec<_>> = BTreeMap::new();
        let mut inside_groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
        let references: Vec<_> = observations.references.into_values().collect();
        if let Some(anchor) = self.anchor {
            seen.insert(anchor);
        }
        for (index, reference) in references.iter().enumerate() {
            let (Some(from), Some(to)) = (
                self.model.entity_index(reference.from.key()),
                self.model.entity_index(reference.to.key()),
            ) else {
                continue;
            };
            if self
                .anchor
                .is_some_and(|anchor| from != anchor && to != anchor)
            {
                continue;
            }
            if self.anchor.is_some() {
                seen.extend([from, to].into_iter().filter(|&id| self.placed(id)));
            }
            if reference.site.is_none() || !self.placed(from) || !self.placed(to) {
                continue;
            }
            if let Some(pair) = self.drawn_pair(from, to) {
                directions.entry(pair).or_default().push(index);
            } else {
                inside_groups
                    .entry(self.key(self.visible_id(from)))
                    .or_default()
                    .push(index);
            }
        }
        let shown_ids: Vec<_> = ids
            .iter()
            .copied()
            .filter(|&id| !self.tests.hides_entity(self.model, id))
            .collect();
        let (outline, items) = self.display_items(&shown_ids, seen);
        let mut filter_impact = DefinitionFilterImpact {
            tests: DefinitionTestImpact {
                definitions: ids.len() - shown_ids.len() + observations.peer_tests.len(),
                files: observations.peer_test_files.len(),
                dependencies: observations.all_pairs.len() - observations.after_tests.len(),
            },
            role_dependencies: observations.after_tests.len() - observations.after_roles.len(),
            minimum_dependencies: 0,
        };
        let directions = directions
            .into_iter()
            .filter_map(|((from, to), sites)| {
                if sites.len() >= minimum {
                    Some(DefinitionDirection { from, to, sites })
                } else {
                    filter_impact.minimum_dependencies += 1;
                    None
                }
            })
            .collect();
        DefinitionMap {
            file: self.file,
            file_hidden: self.tests.hides_file(self.file),
            basis,
            definition_count: ids.len(),
            gap_count: self.model.file_structure(self.file).gaps,
            outline,
            items,
            directions,
            filter_impact,
            direction_basis: [
                observations.all_pairs,
                observations.after_tests,
                observations.after_roles,
            ],
            references,
            inside_groups,
        }
    }

    fn display_items(
        &self,
        local: &[usize],
        peers: BTreeSet<usize>,
    ) -> (Vec<DefinitionMapItem<'a>>, Vec<DefinitionMapItem<'a>>) {
        let mut hidden_members: BTreeMap<_, usize> = BTreeMap::new();
        for &id in local {
            let visible = self.visible_id(id);
            if id != visible {
                *hidden_members.entry(visible).or_default() += 1;
            }
        }
        let item = |id| self.item(id, hidden_members.get(&id).copied().unwrap_or_default());
        let outline = local.iter().copied().map(item).collect();
        let mut items: Vec<_> = if self.anchor.is_some() {
            let mut related = BTreeSet::new();
            for mut peer in peers {
                while related.insert(peer) {
                    let Some(&parent) = self.parents.get(&peer) else {
                        break;
                    };
                    peer = parent;
                }
            }
            related
                .into_iter()
                .filter(|&id| !self.tests.hides_entity(self.model, id))
                .map(item)
                .collect()
        } else {
            local
                .iter()
                .copied()
                .filter(|&id| self.visible_id(id) == id)
                .map(item)
                .collect()
        };
        items.sort_unstable_by_key(|item| item.definition.key.as_str());
        (outline, items)
    }
}

impl SummaryView<'_, '_> {
    /// Projects a recorded file's exact definitions and references. A focused
    /// scene includes the anchor's immediate placed peers in other files.
    ///
    /// # Errors
    /// Returns an error when the file is outside this scope or the focus is
    /// not a placed definition of the file.
    pub fn filtered_definition_map(
        &self,
        path: &str,
        query: DefinitionMapQuery<'_>,
    ) -> Result<DefinitionMap<'_>, SummaryError> {
        if !self.contains(path) {
            return Err(SummaryError::UnknownScope);
        }
        let model = self.summary.graph.snapshot;
        let file = &model.file_row(path).ok_or(SummaryError::UnknownScope)?.path;
        let ids: Vec<_> = model
            .definitions_in_file(file)
            .filter_map(|row| model.entity_index(&row.key))
            .collect();
        let anchor = match query.view {
            DefinitionMapView::Whole => None,
            DefinitionMapView::Focused { anchor } => Some(
                model
                    .entity_index(anchor)
                    .filter(|id| ids.contains(id))
                    .ok_or(SummaryError::UnknownScope)?,
            ),
        };
        let hides_tests =
            self.filter == ReferenceFilter::ExcludeTests && self.summary.test_files_available();
        let tests = DefinitionTests {
            snapshot: hides_tests.then(|| {
                self.summary
                    .graph
                    .evidence
                    .get_or_init(|| SnapshotEvidence::new(model, &[]))
            }),
            policy_paths: self
                .summary
                .policy_tests
                .as_ref()
                .filter(|_| hides_tests)
                .into_iter()
                .flat_map(|tests| tests.files.iter().map(|&node| self.summary.path(node)))
                .collect(),
        };
        let parents = placed_parents(model, file, &ids);
        let groups: BTreeSet<_> = parents.values().copied().collect();
        let folded = groups
            .into_iter()
            .filter(|&id| {
                anchor.is_none() && folded_definition(&model.tables.entities[id], query.expansion)
            })
            .collect();
        let projection = Projection {
            model,
            file,
            anchor,
            tests,
            parents,
            folded,
        };
        let observations = projection.observations(&ids, query.filter.roles);
        let basis = if hides_tests {
            self.basis()
        } else {
            ReferenceBasis::All
        };
        Ok(projection.assemble(&ids, observations, query.filter.minimum_references, basis))
    }
}
