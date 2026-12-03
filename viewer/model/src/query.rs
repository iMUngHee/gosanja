use std::collections::{BTreeMap, BTreeSet};

use gosanja_schema::position::Site;
use gosanja_schema::snapshot::{
    Decl, EntityRow, Evidence, FileRow, GapKind, GapRow, Layer, Manifest, Mechanism, OutlineNode,
    Package, RefRole, Rel, Resolution, SyntaxRow, TargetRow,
};

use crate::coverage::{Coverage, CoverageSlice, relative_to};
use crate::index::SnapshotModel;

/// An offset in a sorted projection and the maximum number of rows to return.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageRequest {
    pub offset: usize,
    pub limit: usize,
}

impl Default for PageRequest {
    fn default() -> Self {
        Self {
            offset: 0,
            limit: 50,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page<'a, T> {
    pub items: Vec<T>,
    pub coverage: Coverage<'a>,
    pub next_offset: Option<usize>,
    /// Number of matching rows before pagination.
    pub total: usize,
}

fn page<T>(
    items: Vec<T>,
    request: PageRequest,
    coverage: Coverage<'_>,
) -> Result<Page<'_, T>, QueryError> {
    let total = items.len();
    let (range, next_offset) = page_window(total, request)?;
    Ok(Page {
        items: items
            .into_iter()
            .skip(range.start)
            .take(range.len())
            .collect(),
        coverage,
        next_offset,
        total,
    })
}

pub(crate) fn page_window(
    len: usize,
    request: PageRequest,
) -> Result<(std::ops::Range<usize>, Option<usize>), QueryError> {
    if !(1..=200).contains(&request.limit) {
        return Err(QueryError::InvalidLimit);
    }
    let offset = request.offset.min(len);
    let end = offset + request.limit.min(len - offset);
    Ok((offset..end, (end < len).then_some(end)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryError {
    InvalidLimit,
    UnknownEntity,
    UnknownScope,
    UnknownTarget,
    UnknownRelation,
    UnknownOutlinePath,
}

impl std::fmt::Display for QueryError {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output.write_str(match self {
            Self::InvalidLimit => "limit must be between 1 and 200",
            Self::UnknownEntity => "entity is not recorded in this snapshot",
            Self::UnknownScope => "scope is not recorded in this snapshot",
            Self::UnknownTarget => "target is not recorded in this snapshot",
            Self::UnknownRelation => "relationship is not recorded in this snapshot",
            Self::UnknownOutlinePath => "outline node is not recorded at this path",
        })
    }
}

impl std::error::Error for QueryError {}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FileSelection<'a> {
    pub scope: Option<&'a str>,
    pub target: Option<&'a str>,
    pub hide_tests: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileNode<'a> {
    Directory(&'a str),
    File(&'a FileRow),
    GapOnly(&'a str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileScope<'a> {
    Recorded(&'a str),
    OutsideScopes,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityDetail<'a> {
    pub row: &'a EntityRow,
    pub syntax: Option<&'a SyntaxRow>,
    pub syntax_coverage: Coverage<'a>,
    pub breadcrumb: Vec<&'a EntityRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityLookup<'a> {
    pub detail: Option<EntityDetail<'a>>,
    pub coverage: Coverage<'a>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlinePage<'a> {
    /// False when no outline was recorded, including entities with a syntax row but no outline.
    pub recorded: bool,
    pub nodes: Page<'a, &'a OutlineNode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Incoming,
    Outgoing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RelationSelection<'a> {
    pub direction: Direction,
    pub kind: Option<Rel>,
    pub scope: Option<&'a str>,
}

/// Identifies a relationship within the snapshot that returned it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RelationId(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Relationship<'a> {
    pub id: RelationId,
    pub from: &'a str,
    pub to: &'a str,
    pub kind: Rel,
    pub roles: Option<&'a [RefRole]>,
    pub mechanism: Option<Mechanism>,
    pub resolution: Option<Resolution>,
    pub provenance: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelationSite<'a> {
    Site { site: &'a Site, syntax_import: bool },
    Evidence(&'a Evidence),
}

type SitePosition<'a> = (Option<&'a str>, Option<u32>, Option<u32>, Option<[u32; 2]>);

impl RelationSite<'_> {
    pub(crate) fn position(&self) -> SitePosition<'_> {
        match self {
            Self::Site { site, .. } => {
                let [line, col, end_line, end_col] = site.range().0;
                (
                    Some(site.file()),
                    Some(line),
                    Some(col),
                    Some([end_line, end_col]),
                )
            }
            Self::Evidence(site) => (site.file.as_deref(), site.line, site.col, site.end),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExternalPackage<'a> {
    pub package: &'a Package,
    pub symbols: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GapSelection<'a> {
    pub kind: Option<GapKind>,
    pub file: Option<&'a str>,
    pub entity: Option<&'a str>,
    pub scope: Option<&'a str>,
}

impl SnapshotModel {
    /// Snapshot provenance, layer states and validated row counts.
    #[must_use]
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// Lists recorded build targets by canonical key.
    ///
    /// # Errors
    ///
    /// Rejects an invalid page limit.
    pub fn targets(&self, request: PageRequest) -> Result<Page<'_, &TargetRow>, QueryError> {
        let items: Vec<_> = self
            .order
            .targets
            .iter()
            .map(|&id| &self.tables.targets[id])
            .collect();
        let coverage = self.coverage(
            &self.all_scopes(),
            &[Layer::Build],
            CoverageSlice::default(),
        );
        page(items, request, coverage)
    }

    /// Lists recorded source files, ordered by path.
    ///
    /// # Errors
    ///
    /// Rejects invalid page limits and unknown scope or target selectors.
    pub fn files(
        &self,
        selection: FileSelection<'_>,
        request: PageRequest,
    ) -> Result<Page<'_, &FileRow>, QueryError> {
        let scopes = self.file_selection_scopes(selection)?;
        let items = self.selected_files(selection, &scopes);
        let coverage = self.file_coverage(selection, &scopes, None, !items.is_empty());
        page(items, request, coverage)
    }

    /// Lists source files visible under both the file selection and the test evidence.
    ///
    /// # Errors
    ///
    /// Rejects invalid page limits and unknown scope or target selectors.
    pub fn visible_files(
        &self,
        selection: FileSelection<'_>,
        visibility: &crate::TestVisibility<'_>,
        request: PageRequest,
    ) -> Result<Page<'_, &FileRow>, QueryError> {
        let scopes = self.file_selection_scopes(selection)?;
        let mut items = self.selected_files(selection, &scopes);
        items.retain(|row| visibility.includes_position(&row.path, None));
        let coverage = self.file_coverage(selection, &scopes, None, !items.is_empty());
        page(items, request, coverage)
    }

    /// Finds the owning scope of an indexed or gap-only file, if a scope contains its path.
    #[must_use]
    pub fn scope_of_file(&self, path: &str) -> Option<FileScope<'_>> {
        (self.file_index(path).is_some()
            || self
                .tables
                .gaps
                .iter()
                .any(|gap| gap.file.as_deref() == Some(path)))
        .then(|| {
            self.file_scope(path)
                .map_or(FileScope::OutsideScopes, |index| {
                    FileScope::Recorded(&self.manifest.scopes[index].path)
                })
        })
    }

    /// Lists one directory's immediate files and subdirectories, including paths known only from gaps.
    ///
    /// # Errors
    ///
    /// Rejects invalid page limits and unknown scope or target selectors.
    pub fn file_children<'a>(
        &'a self,
        directory: &str,
        selection: FileSelection<'_>,
        request: PageRequest,
    ) -> Result<Page<'a, FileNode<'a>>, QueryError> {
        self.file_children_matching(directory, selection, |_| true, request)
    }

    /// Lists immediate paths after applying the shared test evidence.
    ///
    /// # Errors
    ///
    /// Rejects invalid page limits and unknown scope or target selectors.
    pub fn visible_file_children<'a>(
        &'a self,
        directory: &str,
        selection: FileSelection<'_>,
        visibility: &crate::TestVisibility<'_>,
        request: PageRequest,
    ) -> Result<Page<'a, FileNode<'a>>, QueryError> {
        self.file_children_matching(
            directory,
            selection,
            |path| visibility.includes_position(path, None),
            request,
        )
    }

    fn file_children_matching<'a>(
        &'a self,
        directory: &str,
        selection: FileSelection<'_>,
        includes: impl Fn(&str) -> bool,
        request: PageRequest,
    ) -> Result<Page<'a, FileNode<'a>>, QueryError> {
        let scopes = self.file_selection_scopes(selection)?;
        let mut children = BTreeMap::new();
        let mut add = |path: &'a str, node: FileNode<'a>| {
            if includes(path)
                && let Some(tail) = relative_to(path, directory)
            {
                if let Some((segment, _)) = tail.split_once('/') {
                    let end = path.len() - tail.len() + segment.len();
                    children
                        .entry(segment)
                        .or_insert(FileNode::Directory(&path[..end]));
                } else {
                    children.entry(tail).or_insert(node);
                }
            }
        };
        for file in self.selected_files(selection, &scopes) {
            add(&file.path, FileNode::File(file));
        }
        if selection.target.is_none() {
            for path in self
                .tables
                .gaps
                .iter()
                .filter_map(|gap| gap.file.as_deref())
            {
                if self.file_index(path).is_none() && self.file_in_scopes(path, selection, &scopes)
                {
                    add(path, FileNode::GapOnly(path));
                }
            }
        }
        let coverage =
            self.file_coverage(selection, &scopes, Some(directory), !children.is_empty());
        page(children.into_values().collect(), request, coverage)
    }

    /// Looks up an entity together with the facts needed to render its detail.
    #[must_use]
    pub fn entity(&self, key: &str) -> EntityLookup<'_> {
        let Some(id) = self.entity_index(key) else {
            return EntityLookup {
                detail: None,
                coverage: self.coverage(
                    &self.all_scopes(),
                    &[Layer::Base],
                    CoverageSlice::default(),
                ),
            };
        };
        let scopes = self.plausible_entity_scopes(id);
        let slice = || CoverageSlice {
            entity: Some(id),
            observed: true,
            ..CoverageSlice::default()
        };
        let syntax = self.entities[id]
            .syntax
            .map(|index| &self.tables.syntax[index]);
        EntityLookup {
            coverage: self.coverage(&scopes, &[Layer::Base], slice()),
            detail: Some(EntityDetail {
                row: &self.tables.entities[id],
                syntax,
                syntax_coverage: self.coverage(
                    &scopes,
                    &[Layer::Syntax],
                    CoverageSlice {
                        observed: syntax.is_some(),
                        ..slice()
                    },
                ),
                breadcrumb: self.breadcrumb(id),
            }),
        }
    }

    /// Lists one level of canonical containment. With a target, the first page starts at its recorded root.
    ///
    /// # Errors
    ///
    /// Rejects unknown parents, selectors and invalid page limits.
    pub fn children(
        &self,
        parent: Option<&str>,
        selection: FileSelection<'_>,
        request: PageRequest,
    ) -> Result<Page<'_, &EntityRow>, QueryError> {
        self.children_matching(parent, selection, |_| true, request)
    }

    /// Lists visible children after applying the shared test evidence.
    ///
    /// # Errors
    ///
    /// Rejects unknown parents, selectors and invalid page limits.
    pub fn visible_children(
        &self,
        parent: Option<&str>,
        selection: FileSelection<'_>,
        visibility: &crate::TestVisibility<'_>,
        request: PageRequest,
    ) -> Result<Page<'_, &EntityRow>, QueryError> {
        self.children_matching(
            parent,
            selection,
            |row| visibility.includes_entity(&row.key),
            request,
        )
    }

    fn children_matching(
        &self,
        parent: Option<&str>,
        selection: FileSelection<'_>,
        includes: impl Fn(&EntityRow) -> bool,
        request: PageRequest,
    ) -> Result<Page<'_, &EntityRow>, QueryError> {
        let scopes = self.file_selection_scopes(selection)?;
        let parent = parent
            .map(|key| self.entity_index(key).ok_or(QueryError::UnknownEntity))
            .transpose()?;
        let target = selection
            .target
            .and_then(|key| self.target_index(key))
            .map(|id| &self.tables.targets[id]);
        let root = target.and_then(|target| self.entity_index(target.entity.as_deref()?));
        let children = if let Some(parent) = parent {
            &self.entities[parent].children[..]
        } else {
            match root {
                Some(ref root) => std::slice::from_ref(root),
                None => &self.root_entities,
            }
        };
        let items: Vec<_> = children
            .iter()
            .copied()
            .filter(|&child| {
                self.subtree_selected(child, selection, &scopes)
                    || (Some(child) == root && !scopes.is_empty())
            })
            .map(|id| &self.tables.entities[id])
            .filter(|row| includes(row))
            .collect();
        let layers = if target.is_some() {
            &[Layer::Base, Layer::Build][..]
        } else {
            &[Layer::Base]
        };
        let coverage = self.coverage(
            &scopes,
            layers,
            CoverageSlice {
                // A gap may describe a child missing from the snapshot, in a different file.
                target: selection.target,
                test_layers: if selection.hide_tests {
                    &[Layer::Build, Layer::Syntax]
                } else {
                    &[]
                },
                observed: !items.is_empty(),
                ..CoverageSlice::default()
            },
        );
        page(items, request, coverage)
    }

    /// Lists the members of the selected group, or of the selected member's group.
    ///
    /// # Errors
    ///
    /// Rejects unknown entities and invalid page limits.
    pub fn collision_members(
        &self,
        key: &str,
        request: PageRequest,
    ) -> Result<Page<'_, &EntityRow>, QueryError> {
        let entity = self.entity_index(key).ok_or(QueryError::UnknownEntity)?;
        let group = self.entities[entity].group.unwrap_or(entity);
        let items: Vec<_> = self.entities[group]
            .members
            .iter()
            .map(|&id| &self.tables.entities[id])
            .collect();
        let coverage = self.coverage(
            &self.plausible_entity_scopes(group),
            &[Layer::Base],
            CoverageSlice {
                entity: Some(group),
                observed: !items.is_empty(),
                ..CoverageSlice::default()
            },
        );
        page(items, request, coverage)
    }

    /// Lists recorded declaration sites of a multi-declaration entity.
    ///
    /// # Errors
    ///
    /// Rejects unknown entities and invalid page limits.
    pub fn declarations(
        &self,
        key: &str,
        request: PageRequest,
    ) -> Result<Page<'_, &Decl>, QueryError> {
        let entity = self.entity_index(key).ok_or(QueryError::UnknownEntity)?;
        let items: Vec<_> = self.tables.entities[entity]
            .decls
            .iter()
            .flatten()
            .collect();
        let coverage = self.coverage(
            &self.plausible_entity_scopes(entity),
            &[Layer::Base],
            CoverageSlice {
                entity: Some(entity),
                observed: !items.is_empty(),
                ..CoverageSlice::default()
            },
        );
        page(items, request, coverage)
    }

    /// Lists the children of an outline path. An empty path selects the outline's roots.
    ///
    /// # Errors
    ///
    /// Rejects unknown entities, unknown paths and invalid page limits.
    pub fn outline(
        &self,
        key: &str,
        path: &[usize],
        request: PageRequest,
    ) -> Result<OutlinePage<'_>, QueryError> {
        let entity = self.entity_index(key).ok_or(QueryError::UnknownEntity)?;
        let outline = self.entities[entity]
            .syntax
            .and_then(|id| self.tables.syntax[id].outline.as_deref());
        let mut nodes = outline.unwrap_or_default();
        for &index in path {
            nodes = nodes
                .get(index)
                .ok_or(QueryError::UnknownOutlinePath)?
                .children
                .as_deref()
                .unwrap_or_default();
        }
        let coverage = self.coverage(
            &self.plausible_entity_scopes(entity),
            &[Layer::Syntax],
            CoverageSlice {
                entity: Some(entity),
                observed: outline.is_some(),
                ..CoverageSlice::default()
            },
        );
        Ok(OutlinePage {
            recorded: outline.is_some(),
            nodes: page(nodes.iter().collect(), request, coverage)?,
        })
    }

    /// Finds entities by exact key or symbol, then exact, prefix or substring name.
    ///
    /// # Errors
    ///
    /// Rejects an invalid page limit.
    pub fn search(
        &self,
        needle: &str,
        request: PageRequest,
    ) -> Result<Page<'_, &EntityRow>, QueryError> {
        self.search_matching(needle, |_| true, request)
            .map(|(page, _)| page)
    }

    /// Searches visible entities and returns the count excluded by test evidence.
    ///
    /// # Errors
    ///
    /// Rejects an invalid page limit.
    pub fn visible_search(
        &self,
        needle: &str,
        visibility: &crate::TestVisibility<'_>,
        request: PageRequest,
    ) -> Result<(Page<'_, &EntityRow>, usize), QueryError> {
        self.search_matching(needle, |row| visibility.includes_entity(&row.key), request)
    }

    fn search_matching(
        &self,
        needle: &str,
        includes: impl Fn(&EntityRow) -> bool,
        request: PageRequest,
    ) -> Result<(Page<'_, &EntityRow>, usize), QueryError> {
        let mut matches: [Vec<&EntityRow>; 4] = std::array::from_fn(|_| Vec::new());
        let mut excluded = 0;
        if !needle.is_empty() {
            for &id in &self.order.entities {
                let row = &self.tables.entities[id];
                let rank = if row.key == needle || row.symbol.as_deref() == Some(needle) {
                    0
                } else if row.name == needle {
                    1
                } else if row.name.starts_with(needle) {
                    2
                } else if row.name.contains(needle) {
                    3
                } else {
                    continue;
                };
                if includes(row) {
                    matches[rank].push(row);
                } else {
                    excluded += 1;
                }
            }
        }
        let items: Vec<_> = matches.into_iter().flatten().collect();
        let coverage = self.coverage(
            &self.all_scopes(),
            &[Layer::Base],
            CoverageSlice {
                observed: !items.is_empty(),
                ..CoverageSlice::default()
            },
        );
        Ok((page(items, request, coverage)?, excluded))
    }

    /// Lists incoming or outgoing recorded relationships. Incoming coverage accounts for the selected source scopes.
    ///
    /// # Errors
    ///
    /// Rejects unknown nodes, invalid scopes and invalid page limits.
    pub fn relationships(
        &self,
        key: &str,
        selection: RelationSelection<'_>,
        request: PageRequest,
    ) -> Result<Page<'_, Relationship<'_>>, QueryError> {
        let mut scopes = self.selected_scopes(selection.scope)?;
        let entity = self.entity_index(key);
        let ids = match (selection.direction, entity) {
            (Direction::Outgoing, Some(entity)) => {
                let entity_scopes = self.entity_scopes(entity);
                if !entity_scopes.is_empty() {
                    scopes.retain(|scope| entity_scopes.contains(scope));
                }
                &self.entities[entity].outgoing
            }
            (Direction::Incoming, Some(entity)) => &self.entities[entity].incoming,
            (Direction::Incoming, None) => {
                &self.inbound_external[self.external_index(key).ok_or(QueryError::UnknownEntity)?]
            }
            (Direction::Outgoing, None) => return Err(QueryError::UnknownEntity),
        };
        let items = self.selected_relationships(ids.iter().copied(), selection.kind, &scopes);
        let coverage = self.coverage(
            &scopes,
            relation_layers(selection.kind),
            CoverageSlice {
                entity: if selection.direction == Direction::Outgoing {
                    entity
                } else {
                    None
                },
                observed: !items.is_empty(),
                ..CoverageSlice::default()
            },
        );
        page(items, request, coverage)
    }

    /// Returns the sites and evidence for one relationship in file/position order.
    ///
    /// # Errors
    ///
    /// Rejects unknown relationship handles and invalid page limits.
    pub fn relationship_sites(
        &self,
        id: RelationId,
        request: PageRequest,
    ) -> Result<Page<'_, RelationSite<'_>>, QueryError> {
        self.relationship_sites_matching(id, |_| true, request)
            .map(|(page, _)| page)
    }

    /// Lists visible sites and returns the count excluded by test evidence.
    ///
    /// # Errors
    ///
    /// Rejects unknown relationship handles and invalid page limits.
    pub fn visible_relationship_sites(
        &self,
        id: RelationId,
        visibility: &crate::TestVisibility<'_>,
        request: PageRequest,
    ) -> Result<(Page<'_, RelationSite<'_>>, usize), QueryError> {
        let relation_visible = visibility.includes_relation(id);
        self.relationship_sites_matching(
            id,
            |site| relation_visible && visibility.includes_site(site),
            request,
        )
    }

    fn relationship_sites_matching(
        &self,
        id: RelationId,
        includes: impl Fn(RelationSite<'_>) -> bool,
        request: PageRequest,
    ) -> Result<(Page<'_, RelationSite<'_>>, usize), QueryError> {
        let relation = self
            .relations
            .get(id.0)
            .ok_or(QueryError::UnknownRelation)?;
        let mut sites: Vec<_> = relation
            .sites
            .iter()
            .flatten()
            .map(|site| RelationSite::Site {
                site,
                syntax_import: relation
                    .syntax_import_sites
                    .as_ref()
                    .is_some_and(|imports| imports.binary_search(site).is_ok()),
            })
            .chain(
                relation
                    .evidence
                    .iter()
                    .flatten()
                    .map(RelationSite::Evidence),
            )
            .collect();
        let recorded = sites.len();
        sites.retain(|&site| includes(site));
        let excluded = recorded - sites.len();
        sites.sort_by(|left, right| left.position().cmp(&right.position()));
        let entity = relation.from as usize;
        let coverage = self.coverage(
            &self.plausible_entity_scopes(entity),
            relation_layers(Some(relation.rel)),
            CoverageSlice {
                entity: Some(entity),
                observed: !sites.is_empty(),
                ..CoverageSlice::default()
            },
        );
        Ok((page(sites, request, coverage)?, excluded))
    }

    /// Lists external package identities and their recorded symbol counts.
    ///
    /// # Errors
    ///
    /// Rejects an invalid page limit.
    pub fn external_packages(
        &self,
        request: PageRequest,
    ) -> Result<Page<'_, ExternalPackage<'_>>, QueryError> {
        let mut packages = BTreeMap::new();
        for external in &self.tables.externals {
            let package = &external.package;
            let item = packages
                .entry((&package.manager, &package.name, &package.version))
                .or_insert(ExternalPackage {
                    package,
                    symbols: 0,
                });
            item.symbols += 1;
        }
        let coverage = self.coverage(
            &self.all_scopes(),
            &[Layer::Base],
            CoverageSlice {
                observed: !packages.is_empty(),
                ..CoverageSlice::default()
            },
        );
        page(packages.into_values().collect(), request, coverage)
    }

    /// Lists recorded uses of the external symbols in one exact package version.
    ///
    /// # Errors
    ///
    /// Rejects an unknown scope and invalid page limits.
    pub fn external_usages(
        &self,
        package: &Package,
        kind: Option<Rel>,
        scope: Option<&str>,
        request: PageRequest,
    ) -> Result<Page<'_, Relationship<'_>>, QueryError> {
        self.external_usages_matching(package, kind, scope, |_| true, request)
            .map(|(page, _)| page)
    }

    /// Lists visible external usages and returns the count excluded by test evidence.
    ///
    /// # Errors
    ///
    /// Rejects an unknown scope and invalid page limits.
    pub fn visible_external_usages(
        &self,
        package: &Package,
        kind: Option<Rel>,
        scope: Option<&str>,
        visibility: &crate::TestVisibility<'_>,
        request: PageRequest,
    ) -> Result<(Page<'_, Relationship<'_>>, usize), QueryError> {
        self.external_usages_matching(
            package,
            kind,
            scope,
            |relation| visibility.includes_relation(relation.id),
            request,
        )
    }

    fn external_usages_matching(
        &self,
        package: &Package,
        kind: Option<Rel>,
        scope: Option<&str>,
        includes: impl Fn(Relationship<'_>) -> bool,
        request: PageRequest,
    ) -> Result<(Page<'_, Relationship<'_>>, usize), QueryError> {
        let scopes = self.selected_scopes(scope)?;
        let rows = self
            .tables
            .externals
            .iter()
            .enumerate()
            .filter(|(_, row)| row.package == *package)
            .flat_map(|(id, _)| self.inbound_external[id].iter().copied());
        let mut items = self.selected_relationships(rows, kind, &scopes);
        let recorded = items.len();
        items.retain(|&relation| includes(relation));
        let excluded = recorded - items.len();
        let coverage = self.coverage(
            &scopes,
            relation_layers(kind),
            CoverageSlice {
                observed: !items.is_empty(),
                ..CoverageSlice::default()
            },
        );
        Ok((page(items, request, coverage)?, excluded))
    }

    /// Lists gaps recorded in the snapshot with optional kind, file, entity or scope filters.
    ///
    /// # Errors
    ///
    /// Rejects unknown entity/scope selectors and invalid page limits.
    pub fn gaps(
        &self,
        selection: GapSelection<'_>,
        request: PageRequest,
    ) -> Result<Page<'_, &GapRow>, QueryError> {
        self.gaps_matching(selection, |_| true, request)
            .map(|(page, _)| page)
    }

    /// Lists visible gaps and returns the count excluded by test evidence.
    ///
    /// # Errors
    ///
    /// Rejects unknown entity/scope selectors and invalid page limits.
    pub fn visible_gaps(
        &self,
        selection: GapSelection<'_>,
        visibility: &crate::TestVisibility<'_>,
        request: PageRequest,
    ) -> Result<(Page<'_, &GapRow>, usize), QueryError> {
        self.gaps_matching(selection, |gap| visibility.includes_gap(gap), request)
    }

    fn gaps_matching(
        &self,
        selection: GapSelection<'_>,
        includes: impl Fn(&GapRow) -> bool,
        request: PageRequest,
    ) -> Result<(Page<'_, &GapRow>, usize), QueryError> {
        if selection
            .entity
            .is_some_and(|key| self.entity_index(key).is_none())
        {
            return Err(QueryError::UnknownEntity);
        }
        let scopes = self.selected_scopes(selection.scope)?;
        let mut items: Vec<_> = self
            .tables
            .gaps
            .iter()
            .filter(|gap| {
                selection.kind.is_none_or(|kind| gap.gap == kind)
                    && selection
                        .file
                        .is_none_or(|file| gap.file.as_deref() == Some(file))
                    && selection.entity.is_none_or(|entity| {
                        gap.keys.iter().flatten().any(|key| key == entity)
                            || gap
                                .target
                                .as_deref()
                                .and_then(|key| self.target_index(key))
                                .is_some_and(|id| {
                                    self.tables.targets[id].entity.as_deref() == Some(entity)
                                })
                    })
                    && (selection.scope.is_none() || {
                        let found = self.gap_scopes(gap);
                        found.is_empty() || !scopes.is_disjoint(&found)
                    })
            })
            .collect();
        let recorded = items.len();
        items.retain(|gap| includes(gap));
        let excluded = recorded - items.len();
        items.sort_by(|left, right| {
            (left.gap, &left.file, left.range).cmp(&(right.gap, &right.file, right.range))
        });
        let coverage = self.coverage(&scopes, &[], CoverageSlice::default());
        Ok((page(items, request, coverage)?, excluded))
    }

    pub(crate) fn breadcrumb(&self, id: usize) -> Vec<&EntityRow> {
        let mut cursor = Some(id);
        let mut path = Vec::new();
        while let Some(index) = cursor {
            path.push(&self.tables.entities[index]);
            cursor = self.entities[index].parent;
        }
        path.reverse();
        path
    }

    fn selected_scopes(&self, scope: Option<&str>) -> Result<BTreeSet<usize>, QueryError> {
        match scope {
            Some(scope) => self
                .scope_index(scope)
                .map(|scope| BTreeSet::from([scope]))
                .ok_or(QueryError::UnknownScope),
            None => Ok(self.all_scopes()),
        }
    }

    fn plausible_entity_scopes(&self, entity: usize) -> BTreeSet<usize> {
        let scopes = self.entity_scopes(entity);
        if scopes.is_empty() {
            self.all_scopes()
        } else {
            scopes
        }
    }

    fn file_selection_scopes(
        &self,
        selection: FileSelection<'_>,
    ) -> Result<BTreeSet<usize>, QueryError> {
        let mut scopes = self.selected_scopes(selection.scope)?;
        if let Some(target) = selection.target {
            let target = self.target_index(target).ok_or(QueryError::UnknownTarget)?;
            let scope = self.scope_index(&self.tables.targets[target].scope);
            scopes.retain(|&id| Some(id) == scope);
        }
        Ok(scopes)
    }

    fn selected_files(
        &self,
        selection: FileSelection<'_>,
        scopes: &BTreeSet<usize>,
    ) -> Vec<&FileRow> {
        self.order
            .files
            .iter()
            .map(|&id| &self.tables.files[id])
            .filter(|row| {
                (!selection.hide_tests || row.test.is_none())
                    && self.file_in_scopes(&row.path, selection, scopes)
                    && selection
                        .target
                        .is_none_or(|target| includes_target(row, target))
            })
            .collect()
    }

    fn file_in_scopes(
        &self,
        path: &str,
        selection: FileSelection<'_>,
        scopes: &BTreeSet<usize>,
    ) -> bool {
        self.file_scope(path).map_or_else(
            || selection.scope.is_none() && selection.target.is_none(),
            |scope| scopes.contains(&scope),
        )
    }

    fn file_coverage(
        &self,
        selection: FileSelection<'_>,
        scopes: &BTreeSet<usize>,
        directory: Option<&str>,
        observed: bool,
    ) -> Coverage<'_> {
        let layers = if selection.target.is_some() {
            &[Layer::Base, Layer::Build][..]
        } else {
            &[Layer::Base]
        };
        self.coverage(
            scopes,
            layers,
            CoverageSlice {
                target: selection.target,
                directory,
                observed,
                test_layers: if selection.hide_tests {
                    &[Layer::Build]
                } else {
                    &[]
                },
                ..CoverageSlice::default()
            },
        )
    }

    fn subtree_selected(
        &self,
        id: usize,
        selection: FileSelection<'_>,
        scopes: &BTreeSet<usize>,
    ) -> bool {
        if scopes.is_empty() {
            return false;
        }
        let mut pending = vec![id];
        let mut seen = BTreeSet::new();
        while let Some(id) = pending.pop() {
            if !seen.insert(id) {
                continue;
            }
            let row = &self.tables.entities[id];
            let eligible_file = |path: &str| {
                self.file_in_scopes(path, selection, scopes)
                    && selection.target.is_none_or(|target| {
                        self.file_index(path)
                            .is_some_and(|file| includes_target(&self.tables.files[file], target))
                    })
            };
            if (!selection.hide_tests || row.test.is_none())
                && (row.def.as_ref().is_some_and(|def| eligible_file(&def.file))
                    || row
                        .decls
                        .iter()
                        .flatten()
                        .any(|decl| eligible_file(&decl.file))
                    || (row.def.is_none()
                        && row.decls.is_none()
                        && selection.scope.is_none()
                        && selection.target.is_none()))
            {
                return true;
            }
            pending.extend(
                self.entities[id]
                    .children
                    .iter()
                    .chain(&self.entities[id].members)
                    .copied(),
            );
        }
        false
    }

    fn selected_relationships(
        &self,
        ids: impl Iterator<Item = usize>,
        kind: Option<Rel>,
        scopes: &BTreeSet<usize>,
    ) -> Vec<Relationship<'_>> {
        let mut items = Vec::new();
        for id in ids {
            let row = &self.relations[id];
            if kind.is_some_and(|kind| kind != row.rel) || scopes.is_empty() {
                continue;
            }
            if scopes.len() != self.manifest.scopes.len() {
                let sites = row.sites.iter().flatten().map(Site::file);
                let evidence = row
                    .evidence
                    .iter()
                    .flatten()
                    .filter_map(|site| site.file.as_deref());
                let found: BTreeSet<_> = sites
                    .chain(evidence)
                    .filter_map(|path| self.file_scope(path))
                    .collect();
                let found = if found.is_empty() {
                    self.entity_scopes(row.from as usize)
                } else {
                    found
                };
                if !found.is_empty() && found.is_disjoint(scopes) {
                    continue;
                }
            }
            items.push(Relationship {
                id: RelationId(id),
                from: self.node_key(row.from),
                to: self.node_key(row.to),
                kind: row.rel,
                roles: row.roles.as_deref(),
                mechanism: row.mechanism,
                resolution: row.resolution,
                provenance: &row.src,
            });
        }
        items.sort_unstable_by(|left, right| {
            (
                left.from,
                left.kind,
                left.to,
                left.mechanism,
                left.resolution,
                left.provenance,
                left.id.0,
            )
                .cmp(&(
                    right.from,
                    right.kind,
                    right.to,
                    right.mechanism,
                    right.resolution,
                    right.provenance,
                    right.id.0,
                ))
        });
        items
    }
}

fn includes_target(file: &FileRow, target: &str) -> bool {
    file.targets.as_ref().is_some_and(|keys| {
        keys.binary_search_by(|key| key.as_str().cmp(target))
            .is_ok()
    })
}

fn relation_layers(kind: Option<Rel>) -> &'static [Layer] {
    match kind {
        Some(Rel::Call) => &[Layer::Calls],
        Some(Rel::ImplSelfType | Rel::ImplTrait) => &[Layer::Syntax],
        Some(_) => &[Layer::Base],
        None => &[Layer::Base, Layer::Syntax, Layer::Calls],
    }
}
