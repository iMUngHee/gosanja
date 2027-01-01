use std::collections::{BTreeMap, BTreeSet};

use gosanja_schema::snapshot::RefRole;

use crate::coverage::relative_to;
use crate::{PageRequest, SnapshotModel, UnavailableScope};

use super::super::tree::common_directory;
use super::super::{EdgeReferenceSite, NodeId};
use super::dependencies::matches_roles;
use super::references::directory;
use super::{
    Dependencies, DependencyGrouping, DependencySite, ItemCounts, ReferenceBasis, Selection,
    SummaryError, SummaryPage, SummaryView,
};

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
    ModuleDirectory { module: &'a str, path: &'a str },
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MapQuery<'a> {
    pub grouping: MapGrouping,
    pub expanded: &'a [MapItemId<'a>],
    pub filter: MapFilter<'a>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapItem<'a> {
    pub id: MapItemId<'a>,
    pub parent: Option<MapItemId<'a>>,
    pub expanded: bool,
    pub counts: ItemCounts,
    pub scope_gap: Option<UnavailableScope<'a>>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MapCardDetails<'a> {
    pub recorded_gaps: usize,
    pub hidden_test_files: usize,
    pub representative_file: Option<&'a str>,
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
    pub(super) sites: Vec<EdgeReferenceSite<'a>>,
}

impl<'a> FilteredDependency<'a> {
    /// The number of sites in this direction's filtered evidence list.
    #[must_use]
    pub fn references(&self) -> usize {
        self.sites.len()
    }

    /// Groups the same retained sites by depending file or referenced definition.
    #[must_use]
    pub fn grouped(&self, grouping: DependencyGrouping) -> Dependencies<'a> {
        let mut result = Dependencies::default();
        for &site in &self.sites {
            result.push(DependencySite::from(site), grouping);
        }
        result.sort_groups();
        result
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
pub(super) struct DirectionSites<'a> {
    pub(super) after_tests: usize,
    pub(super) sites: Vec<EdgeReferenceSite<'a>>,
}

/// The card that shows each file, after the containers expanded around it.
type CardPaths<'a> = BTreeMap<NodeId, Vec<MapItemId<'a>>>;

#[derive(Debug)]
pub(super) struct MapProjection<'a> {
    pub(super) paths: CardPaths<'a>,
    pub(super) items: BTreeMap<MapItemId<'a>, MapItem<'a>>,
    pub(super) directions: BTreeMap<(MapItemId<'a>, MapItemId<'a>), DirectionSites<'a>>,
    pub(super) hidden_test_files: usize,
}

impl SummaryView<'_, '_> {
    /// The unavailable scope named by a directory selection, if recorded.
    #[must_use]
    pub fn selected_scope_gap(&self) -> Option<UnavailableScope<'_>> {
        let Selection::Directory(path) = &self.selection else {
            return None;
        };
        self.summary
            .graph
            .snapshot
            .unavailable_scopes()
            .into_iter()
            .find(|scope| scope.path == path)
    }
    /// Projects visible items and their internal dependencies using one ordered filter sequence.
    ///
    /// Test-file exclusion precedes any selected role and minimum direction size. The threshold
    /// applies to directions between their actual visible endpoints after expanding containers.
    /// A target without a recorded definition remains on its original aggregate endpoint.
    #[must_use]
    pub fn filtered_map(&self, query: MapQuery<'_>) -> FilteredMap<'_> {
        let MapProjection {
            items,
            directions,
            hidden_test_files,
            ..
        } = self.map_projection(query);
        let mut hidden = FilterTally::default();
        hidden.tests.files = hidden_test_files;
        let dependencies = directions
            .into_iter()
            .filter_map(|((from, to), mut direction)| {
                if direction.after_tests == 0 {
                    hidden.tests.dependencies += 1;
                } else if direction.sites.is_empty() {
                    hidden.roles.dependencies += 1;
                } else if direction.sites.len() < query.filter.minimum_references {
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
            items: items.into_values().collect(),
            dependencies,
            hidden,
        }
    }

    /// Counts incoming and outgoing reference sites between the selected map items
    /// and files outside this view. The minimum size only filters drawn directions.
    #[must_use]
    pub fn outside_references(
        &self,
        query: MapQuery<'_>,
        selected: &BTreeSet<MapItemId<'_>>,
    ) -> (usize, usize) {
        let paths = self.map_cards(query.grouping, query.expanded);
        let mut incoming = 0;
        let mut outgoing = 0;
        for pair in self.shown_pairs() {
            let (path, count) = match (paths.get(&pair.from), paths.get(&pair.to)) {
                (None, Some(to)) => (to, &mut incoming),
                (Some(from), None) => (from, &mut outgoing),
                _ => continue,
            };
            if path.last().is_some_and(|item| selected.contains(item)) {
                *count += pair
                    .evidence(self.summary)
                    .filter(|row| matches_roles(row.roles, query.filter.roles))
                    .count();
            }
        }
        (incoming, outgoing)
    }

    /// Returns gap counts, hidden test file counts and policy-module representatives.
    ///
    /// Recorded counts follow placed files even when the scene hides test cards.
    /// Representative files come from visible members.
    #[must_use]
    pub fn map_card_details(
        &self,
        query: MapQuery<'_>,
    ) -> BTreeMap<MapItemId<'_>, MapCardDetails<'_>> {
        let mut recorded = BTreeMap::new();
        for gap in self.gaps() {
            if let Some(node) = gap.file.and_then(|path| self.summary.node(path)) {
                *recorded.entry(node).or_insert(0) += 1;
            }
        }
        let mut details = BTreeMap::<_, MapCardDetails<'_>>::new();
        for (node, cards) in self.map_cards(query.grouping, query.expanded) {
            let count = recorded.get(&node).copied().unwrap_or(0);
            let visible = self.includes(node);
            for &card in &cards {
                let detail = details.entry(card).or_default();
                detail.recorded_gaps += count;
                detail.hidden_test_files += usize::from(!visible);
            }
            if let Some(card @ MapItemId::PolicyModule(_)) = cards.first().copied()
                && visible
            {
                let path = self.summary.path(node);
                let rank = |path: &str| {
                    Some((
                        path.bytes().filter(|&byte| byte == b'/').count(),
                        SnapshotModel::entry_file_rank(path)?,
                    ))
                };
                if let Some(priority) = rank(path) {
                    let representative = &mut details.entry(card).or_default().representative_file;
                    if representative
                        .and_then(|current| Some((rank(current)?, current)))
                        .is_none_or(|current| (priority, path) < current)
                    {
                        *representative = Some(path);
                    }
                }
            }
        }
        details
    }

    /// Lists the containers that hold everything on this map by themselves, from the outside in.
    ///
    /// Expanding them shows the first items there is a choice between.
    #[must_use]
    pub fn lone_containers(&self, grouping: MapGrouping) -> Vec<MapItemId<'_>> {
        let cards = self.map_cards(grouping, &[]);
        let files = || {
            cards
                .iter()
                .filter(|(node, _)| self.includes(**node))
                .map(|(&node, path)| (path[0], self.summary.path(node)))
        };
        let gaps = self.unavailable_inside();
        // A scope with something inside is a folder to open and not an item to choose.
        let holds_items = |scope: &str| {
            files()
                .map(|(_, path)| path)
                .chain(gaps.iter().map(|(_, other)| other.path))
                .any(|path| relative_to(path, scope).is_some())
        };
        let places = files()
            .map(|(top, path)| (top, Some(path)))
            .chain(gaps.iter().map(|(base, scope)| {
                let item = (!holds_items(scope.path)).then_some(scope.path);
                (container(scope.path, base, None).0, item)
            }));
        let mut shared: Option<MapItemId<'_>> = None;
        let mut inner: Option<&str> = None;
        for (top, item) in places {
            if *shared.get_or_insert(top) != top {
                return Vec::new();
            }
            if let Some(folder) = item.map(directory) {
                inner = Some(inner.map_or(folder, |inner| common_directory(inner, folder)));
            }
        }
        let (Some(top), Some(inner)) = (shared, inner) else {
            return Vec::new();
        };
        let (mut outer, module) = match top {
            MapItemId::Directory(path) => (path, None),
            MapItemId::PolicyModule(name) => (
                self.map_directory(&self.summary.modules[name].files),
                Some(name),
            ),
            MapItemId::File(_) | MapItemId::ModuleDirectory { .. } => return Vec::new(),
        };
        let mut containers = vec![top];
        while relative_to(inner, outer).is_some_and(|rest| !matches!(rest, "" | ".")) {
            let (id, path) = container(inner, outer, module);
            containers.push(id);
            outer = path;
        }
        containers
    }

    /// Unavailable scopes below this map's own directory, with that directory.
    fn unavailable_inside(&self) -> Vec<(&str, UnavailableScope<'_>)> {
        let base = match &self.selection {
            Selection::Snapshot => ".",
            Selection::Directory(path) => path,
            Selection::PolicyModule(_) | Selection::Cycle => return Vec::new(),
        };
        if self.capture_filter.is_some() {
            return Vec::new();
        }
        let snapshot = self.summary.graph.snapshot;
        snapshot
            .unavailable_scopes()
            .into_iter()
            .filter(|scope| {
                scope.path != "." && scope.path != base && relative_to(scope.path, base).is_some()
            })
            .map(|scope| (base, scope))
            .collect()
    }

    pub(super) fn map_projection(&self, query: MapQuery<'_>) -> MapProjection<'_> {
        let paths = self.map_cards(query.grouping, query.expanded);
        let snapshot = self.summary.graph.snapshot;
        let mut items = BTreeMap::<_, MapItem<'_>>::new();
        let mut hidden_test_files = 0;
        for (&node, path) in &paths {
            if !self.includes(node) {
                hidden_test_files += 1;
                continue;
            }
            let definitions = snapshot
                .definitions_in_file(self.summary.path(node))
                .count();
            let mut parent = None;
            for (index, &id) in path.iter().enumerate() {
                let entry = items.entry(id).or_insert(MapItem {
                    id,
                    parent,
                    expanded: index + 1 < path.len(),
                    counts: ItemCounts::default(),
                    scope_gap: None,
                });
                entry.counts.files += 1;
                entry.counts.definitions += definitions;
                parent = Some(id);
            }
        }
        for (base, scope) in self.unavailable_inside() {
            let mut directory = base;
            let mut parent = None;
            loop {
                let (id, path) = container(scope.path, directory, None);
                let expanded = path != scope.path && query.expanded.contains(&id);
                let card = items.entry(id).or_insert(MapItem {
                    id,
                    parent,
                    expanded,
                    counts: ItemCounts::default(),
                    scope_gap: None,
                });
                card.expanded |= expanded;
                card.scope_gap.get_or_insert(scope);
                if !expanded {
                    break;
                }
                directory = path;
                parent = Some(id);
            }
        }

        let hide_test_sites = self.selection == Selection::Cycle && self.excludes_test_sites();
        let mut directions = BTreeMap::<_, DirectionSites<'_>>::new();
        for pair in &self.summary.graph.data.projection.edges {
            let (Some(source), Some(target)) = (paths.get(&pair.from), paths.get(&pair.to)) else {
                continue;
            };
            if pair.from == pair.to {
                continue;
            }
            let from = source[source.len() - 1];
            let visible = self.includes(pair.from) && self.includes(pair.to);
            for site in &pair.sites {
                let row = site.reference(snapshot);
                let to = if row.site.target.is_some() {
                    target[target.len() - 1]
                } else {
                    target[0]
                };
                if from == to {
                    continue;
                }
                let direction = directions.entry((from, to)).or_default();
                if !visible || (hide_test_sites && site.test) {
                    continue;
                }
                direction.after_tests += 1;
                if matches_roles(row.roles, query.filter.roles) {
                    direction.sites.push(row);
                }
            }
        }

        MapProjection {
            paths,
            items,
            directions,
            hidden_test_files,
        }
    }

    fn map_cards(&self, grouping: MapGrouping, expanded: &[MapItemId<'_>]) -> CardPaths<'_> {
        let base = match &self.selection {
            Selection::Snapshot | Selection::Cycle => ".",
            Selection::Directory(path) => path,
            Selection::PolicyModule(_) => self.map_directory(&self.members),
        };
        let expanded: BTreeSet<_> = expanded.iter().copied().collect();
        let mut modules = BTreeMap::new();
        let mut module_dirs = BTreeMap::new();
        if grouping == MapGrouping::PolicyModules && self.selection != Selection::Cycle {
            for (name, module) in &self.summary.modules {
                if !module.files.is_subset(&self.members) {
                    continue;
                }
                module_dirs.insert(name.as_str(), self.map_directory(&module.files));
                for &node in &module.files {
                    modules
                        .entry(node)
                        .and_modify(|group| *group = None)
                        .or_insert(Some(name.as_str()));
                }
            }
        }
        let policy_frames: BTreeSet<_> = if self.selection == Selection::Snapshot
            && self.summary.graph.snapshot.manifest().is_composite()
        {
            module_dirs
                .values()
                .filter(|&&path| path != ".")
                .map(|path| MapItemId::Directory(path.split('/').next().unwrap_or(path)))
                .collect()
        } else {
            BTreeSet::new()
        };
        self.members
            .iter()
            .map(|&node| {
                let path = self.summary.path(node);
                let mut id = if grouping == MapGrouping::Files || self.selection == Selection::Cycle
                {
                    MapItemId::File(path)
                } else if let Some(Some(module)) = modules.get(&node) {
                    MapItemId::PolicyModule(module)
                } else {
                    child(path, base, None)
                };
                let mut cards = vec![id];
                while expanded.contains(&id) || cards.len() == 1 && policy_frames.contains(&id) {
                    id = match id {
                        MapItemId::File(_) => break,
                        MapItemId::Directory(directory) => child(path, directory, None),
                        MapItemId::PolicyModule(module) => {
                            child(path, module_dirs[module], Some(module))
                        }
                        MapItemId::ModuleDirectory {
                            module,
                            path: directory,
                        } => child(path, directory, Some(module)),
                    };
                    cards.push(id);
                }
                (node, cards)
            })
            .collect()
    }

    fn map_directory(&self, nodes: &BTreeSet<NodeId>) -> &str {
        let mut dirs = nodes.iter().map(|&node| directory(self.summary.path(node)));
        dirs.next()
            .map_or(".", |first| dirs.fold(first, common_directory))
    }
}

/// The card that stands for a directory, or for the first directory on the way to it.
fn container<'a>(path: &'a str, base: &str, module: Option<&'a str>) -> (MapItemId<'a>, &'a str) {
    let path = match child(path, base, module) {
        MapItemId::Directory(path) | MapItemId::ModuleDirectory { path, .. } => path,
        _ => path,
    };
    let id = module.map_or(MapItemId::Directory(path), |module| {
        MapItemId::ModuleDirectory { module, path }
    });
    (id, path)
}

fn child<'a>(path: &'a str, base: &str, module: Option<&'a str>) -> MapItemId<'a> {
    let directory = relative_to(path, base).and_then(|relative| {
        relative
            .find('/')
            .map(|end| &path[..path.len() - relative.len() + end])
    });
    directory.map_or(MapItemId::File(path), |path| {
        module.map_or(MapItemId::Directory(path), |module| {
            MapItemId::ModuleDirectory { module, path }
        })
    })
}
