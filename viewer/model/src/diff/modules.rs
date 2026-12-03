use std::collections::{BTreeMap, BTreeSet};

use crate::index::Relation;
use crate::load::valid_path;
use crate::{LoadError, LoadErrorKind};
use gosanja_schema::diff::{EntityCounts, Excluded};
use gosanja_schema::snapshot::{EntityRow, ExternalRow, Rel};

use super::impact::{SideEvidence, placement_files};
use super::load::Pair;
use super::{
    DiffQueryError, EntityChange, PackageChanges, Tags, TestView, VisibilityCounts, record_count,
};

/// A handle local to one immutable diff model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModuleId(pub u32);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleRule {
    pub path: String,
    pub prefix: bool,
    pub module: String,
    pub cluster: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClusterDependency {
    pub from: String,
    pub to: String,
    pub test_only: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModuleProfile {
    pub rules: Vec<ModuleRule>,
    /// When absent, rank the observed modules. When supplied, rank their policy clusters.
    pub allowed_dependencies: Option<Vec<ClusterDependency>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgePolicy {
    Unspecified,
    WithinCluster,
    Allowed,
    AllowedTestOnly,
    Violation,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModuleTotals {
    pub files: [usize; 2],
    pub file_lines: [u64; 2],
    pub entities: usize,
    pub unmeasured_bodies: usize,
    pub changes: EntityCounts,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleNode {
    pub id: ModuleId,
    pub path: String,
    pub cluster: String,
    pub layer: usize,
    pub ordinal: usize,
    pub recorded: ModuleTotals,
    pub without_tests: ModuleTotals,
}

impl ModuleNode {
    #[must_use]
    pub const fn totals(&self, view: TestView) -> &ModuleTotals {
        match view {
            TestView::Include => &self.recorded,
            TestView::HideTests => &self.without_tests,
        }
    }

    pub(super) fn present(&self, view: TestView) -> bool {
        let totals = self.totals(view);
        totals.files != [0; 2] || totals.entities > 0
    }

    pub(super) fn tags(&self) -> Tags {
        Tags {
            test_only: !self.present(TestView::HideTests),
            ..Tags::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleEdge {
    pub from: ModuleId,
    pub to: ModuleId,
    pub recorded: [u32; 2],
    pub without_tests: [u32; 2],
    pub reverse: bool,
    pub policy: EdgePolicy,
}

impl ModuleEdge {
    #[must_use]
    pub const fn counts(&self, view: TestView) -> [u32; 2] {
        match view {
            TestView::Include => self.recorded,
            TestView::HideTests => self.without_tests,
        }
    }

    #[must_use]
    pub fn delta(&self, view: TestView) -> i64 {
        let [old, new] = self.counts(view);
        i64::from(new) - i64::from(old)
    }

    pub(super) fn present(&self, view: TestView) -> bool {
        self.counts(view) != [0; 2]
    }

    pub(super) const fn in_module(&self, module: Option<ModuleId>) -> bool {
        match module {
            Some(id) => id.0 == self.from.0 || id.0 == self.to.0,
            None => true,
        }
    }

    pub(super) fn tags(&self) -> Tags {
        Tags {
            test_only: !self.present(TestView::HideTests),
            ..Tags::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreemapEntity {
    pub module: ModuleId,
    pub old_module: Option<ModuleId>,
    pub new_module: Option<ModuleId>,
    pub name: String,
    pub old_entity_key: Option<String>,
    pub new_entity_key: Option<String>,
    pub change: EntityChange,
    pub test_only: bool,
    pub contains_children: bool,
    pub recorded_body_lines: [Option<u64>; 2],
    pub body_lines_without_tests: [Option<u64>; 2],
}

impl TreemapEntity {
    #[must_use]
    pub fn weight(&self, view: TestView) -> Option<u64> {
        if self.contains_children {
            return None;
        }
        let body_lengths = match view {
            TestView::Include => self.recorded_body_lines,
            TestView::HideTests => self.body_lines_without_tests,
        };
        body_lengths
            .into_iter()
            .flatten()
            .max()
            .filter(|&weight| weight != 0)
    }

    pub(super) fn tags(&self) -> Tags {
        Tags {
            test_only: self.test_only,
            ..Tags::default()
        }
    }
}

#[derive(Debug)]
pub(super) struct Graph {
    pub modules: Vec<ModuleNode>,
    pub edges: Vec<ModuleEdge>,
    pub treemap: Vec<TreemapEntity>,
    pub filtered_packages: Option<PackageChanges>,
    file_modules: [Vec<ModuleId>; 2],
    unassigned: [[usize; 2]; 2],
    pub unassigned_entities: [usize; 2],
    entity_modules: [Vec<Option<ModuleId>>; 2],
}

#[derive(Clone, Copy, Default)]
struct References {
    all: [u32; 2],
    production: [u32; 2],
}

fn profile_error(detail: &str) -> LoadError {
    LoadError::new(
        LoadErrorKind::Malformed,
        "diff module profile",
        None,
        detail,
    )
}

fn module_rule<'a>(path: &str, rules: &'a [&ModuleRule]) -> Option<&'a ModuleRule> {
    rules.iter().copied().find(|rule| {
        path == rule.path
            || (rule.prefix
                && (rule.path == "."
                    || path
                        .strip_prefix(&rule.path)
                        .is_some_and(|rest| rest.starts_with('/'))))
    })
}

impl Graph {
    pub fn build(
        sides: &[SideEvidence<'_>; 2],
        profile: &ModuleProfile,
    ) -> Result<Self, LoadError> {
        let mut paths = BTreeSet::new();
        let mut rules: Vec<_> = profile.rules.iter().collect();
        for rule in &rules {
            if (rule.path != "." && !valid_path(&rule.path))
                || rule.module.is_empty()
                || rule.cluster.is_empty()
                || !paths.insert((&rule.path, rule.prefix))
            {
                return Err(profile_error("invalid or duplicate module rule"));
            }
        }
        rules.sort_unstable_by_key(|rule| {
            let length = if rule.path == "." { 0 } else { rule.path.len() };
            (std::cmp::Reverse(length), rule.prefix)
        });
        let mapped = sides.each_ref().map(|side| {
            side.snapshot
                .tables
                .files
                .iter()
                .map(|file| {
                    if let Some(rule) = module_rule(&file.path, &rules) {
                        return (rule.cluster.clone(), rule.module.clone());
                    }
                    let parent = file.path.rsplit_once('/').map_or(".", |(dir, _)| dir);
                    (
                        side.snapshot.manifest.scopes[0].path.clone(),
                        parent.to_owned(),
                    )
                })
                .collect::<Vec<_>>()
        });
        let names: BTreeSet<_> = mapped.iter().flatten().cloned().collect();
        let ids = names
            .into_iter()
            .enumerate()
            .map(|(i, name)| {
                u32::try_from(i)
                    .map(|id| (name, ModuleId(id)))
                    .map_err(|_| profile_error("too many module handles"))
            })
            .collect::<Result<BTreeMap<_, _>, _>>()?;
        if let Some(allowed) = &profile.allowed_dependencies {
            let clusters: BTreeSet<_> = rules
                .iter()
                .map(|rule| rule.cluster.as_str())
                .chain(ids.keys().map(|(cluster, _)| cluster.as_str()))
                .collect();
            let mut pairs = BTreeSet::new();
            if allowed.iter().any(|rule| {
                !clusters.contains(rule.from.as_str())
                    || !clusters.contains(rule.to.as_str())
                    || !pairs.insert((&rule.from, &rule.to, rule.test_only))
            }) {
                return Err(profile_error(
                    "unknown cluster or duplicate dependency rule",
                ));
            }
        }
        let file_modules: [Vec<ModuleId>; 2] =
            mapped.map(|files| files.iter().map(|name| ids[name]).collect());
        let entity_modules = [0, 1].map(|side| {
            let snapshot = sides[side].snapshot;
            placement_files(snapshot)
                .into_iter()
                .map(|file| {
                    file.and_then(|path| snapshot.file_index(path))
                        .map(|id| file_modules[side][id])
                })
                .collect()
        });
        let modules = ids
            .into_iter()
            .map(|((cluster, path), id)| ModuleNode {
                id,
                path,
                cluster,
                layer: 0,
                ordinal: 0,
                recorded: ModuleTotals::default(),
                without_tests: ModuleTotals::default(),
            })
            .collect();
        let mut graph = Self {
            modules,
            edges: Vec::new(),
            treemap: Vec::new(),
            filtered_packages: None,
            file_modules,
            unassigned: [[0; 2]; 2],
            unassigned_entities: [0; 2],
            entity_modules,
        };
        graph.count(sides, profile.allowed_dependencies.as_deref());
        order(
            &mut graph.modules,
            &mut graph.edges,
            profile.allowed_dependencies.is_some(),
        );
        Ok(graph)
    }

    pub fn assign_entity(&self, side: usize, id: usize) -> Option<ModuleId> {
        self.entity_modules[side][id]
    }

    pub fn check_module(&self, module: Option<ModuleId>) -> Result<(), DiffQueryError> {
        if module.is_some_and(|module| module.0 as usize >= self.modules.len()) {
            Err(DiffQueryError::UnknownModule)
        } else {
            Ok(())
        }
    }

    pub fn unassigned(&self, view: TestView) -> [usize; 2] {
        [
            self.unassigned[0][view.index()],
            self.unassigned[1][view.index()],
        ]
    }

    pub fn module_counts(&self, view: TestView) -> VisibilityCounts {
        let mut counts = VisibilityCounts::default();
        for module in &self.modules {
            record_count(&mut counts, module.tags(), module.present(view));
        }
        counts
    }

    pub fn edge_counts(&self, view: TestView) -> VisibilityCounts {
        let mut counts = VisibilityCounts::default();
        for edge in &self.edges {
            record_count(&mut counts, edge.tags(), edge.present(view));
        }
        counts
    }

    fn count(&mut self, sides: &[SideEvidence<'_>; 2], allowed: Option<&[ClusterDependency]>) {
        let mut edges = BTreeMap::<(ModuleId, ModuleId), References>::new();
        for (i, side) in sides.iter().enumerate() {
            let snapshot = side.snapshot;
            for (file, module) in self.file_modules[i].iter().enumerate() {
                let node = &mut self.modules[module.0 as usize];
                let [total, prod] = side.file_lines(file);
                node.recorded.files[i] += 1;
                node.recorded.file_lines[i] = node.recorded.file_lines[i].saturating_add(total);
                if side.files[file].is_none() {
                    node.without_tests.files[i] += 1;
                    node.without_tests.file_lines[i] =
                        node.without_tests.file_lines[i].saturating_add(prod);
                }
            }
            for relation in &snapshot.relations {
                let target = relation.to as usize;
                if relation.rel != Rel::Ref || target >= snapshot.tables.entities.len() {
                    continue;
                }
                let site = relation.sites.as_ref().and_then(|sites| sites.first());
                let test = relation_is_test(side, relation);
                let source = site
                    .and_then(|site| snapshot.file_index(site.file()))
                    .map(|file| self.file_modules[i][file]);
                let target = self.assign_entity(i, target);
                let (Some(source), Some(target)) = (source, target) else {
                    self.unassigned[i][0] += 1;
                    self.unassigned[i][1] += usize::from(!test);
                    continue;
                };
                if source != target {
                    let counts = edges.entry((source, target)).or_default();
                    counts.all[i] += 1;
                    counts.production[i] += u32::from(!test);
                }
            }
        }
        self.edges = edges
            .into_iter()
            .map(|((from, to), counts)| {
                let src = &self.modules[from.0 as usize].cluster;
                let dest = &self.modules[to.0 as usize].cluster;
                let policy = match allowed {
                    None => EdgePolicy::Unspecified,
                    Some(_) if src == dest => EdgePolicy::WithinCluster,
                    Some(rules)
                        if rules
                            .iter()
                            .any(|r| r.from == *src && r.to == *dest && !r.test_only) =>
                    {
                        EdgePolicy::Allowed
                    }
                    Some(rules)
                        if counts.production == [0; 2]
                            && rules
                                .iter()
                                .any(|r| r.from == *src && r.to == *dest && r.test_only) =>
                    {
                        EdgePolicy::AllowedTestOnly
                    }
                    Some(_) => EdgePolicy::Violation,
                };
                ModuleEdge {
                    from,
                    to,
                    recorded: counts.all,
                    without_tests: counts.production,
                    reverse: false,
                    policy,
                }
            })
            .collect();
    }

    pub fn add_entity(
        &mut self,
        pair: Pair,
        change: EntityChange,
        test_only: bool,
        sides: &[SideEvidence<'_>; 2],
    ) {
        let [old_module, new_module] =
            [0, 1].map(|i| pair.indexes[i].and_then(|id| self.assign_entity(i, id)));
        let Some(module) = new_module.or(old_module) else {
            self.unassigned_entities[0] += 1;
            self.unassigned_entities[1] += usize::from(!test_only);
            return;
        };
        let entity = |i: usize| pair.indexes[i].map(|id| &sides[i].snapshot.tables.entities[id]);
        let body_lengths =
            [0, 1].map(|i| pair.indexes[i].map_or([None; 2], |id| sides[i].body_lines(id)));
        let contains_children = [0, 1].into_iter().any(|i| {
            pair.indexes[i].is_some_and(|id| {
                let links = &sides[i].snapshot.entities[id];
                !links.children.is_empty() || !links.members.is_empty()
            })
        });
        let copy_symbol = |entity: &EntityRow| {
            let EntityRow { key, .. } = entity;
            key.clone()
        };
        let node = &mut self.modules[module.0 as usize];
        node.recorded.entities += 1;
        node.recorded.unmeasured_bodies +=
            usize::from(body_lengths.iter().all(|size| size[0].is_none()));
        change.count(&mut node.recorded.changes);
        if !test_only {
            node.without_tests.entities += 1;
            node.without_tests.unmeasured_bodies +=
                usize::from(body_lengths.iter().all(|size| size[1].is_none()));
            change.count(&mut node.without_tests.changes);
        }
        self.treemap.push(TreemapEntity {
            module,
            old_module,
            new_module,
            name: entity(1)
                .or_else(|| entity(0))
                .map_or_else(String::new, |entity| entity.name.clone()),
            old_entity_key: entity(0).map(copy_symbol),
            new_entity_key: entity(1).map(copy_symbol),
            change,
            test_only,
            contains_children,
            recorded_body_lines: body_lengths.map(|size| size[0]),
            body_lines_without_tests: body_lengths.map(|size| size[1]),
        });
    }

    pub fn entities_in(&self, module: ModuleId) -> &[TreemapEntity] {
        let start = self.treemap.partition_point(|row| row.module < module);
        let end = self.treemap.partition_point(|row| row.module <= module);
        &self.treemap[start..end]
    }

    pub fn sort_treemap(&mut self) {
        self.treemap.sort_unstable_by(|a, b| {
            a.module
                .cmp(&b.module)
                .then(a.old_entity_key.cmp(&b.old_entity_key))
                .then(a.new_entity_key.cmp(&b.new_entity_key))
        });
    }
}

fn relation_is_test(side: &SideEvidence<'_>, relation: &Relation) -> bool {
    side.entities[relation.from as usize].is_some()
        || side
            .entities
            .get(relation.to as usize)
            .is_some_and(Option::is_some)
        || relation
            .sites
            .as_ref()
            .and_then(|sites| sites.first())
            .is_some_and(|site| side.site_is_test(site.file(), Some(site.range().start().0)))
}

pub(super) fn filtered_packages(
    sides: &[SideEvidence<'_>; 2],
    excluded: &[Excluded],
) -> Option<PackageChanges> {
    let packages = sides.each_ref().map(|side| {
        let snapshot = side.snapshot;
        snapshot
            .relations
            .iter()
            .filter(|rel| !relation_is_test(side, rel))
            .filter(|rel| {
                !rel.src
                    .strip_prefix("adapter:")
                    .and_then(|source| source.rsplit_once('/'))
                    .is_some_and(|(_, layer)| match layer {
                        "syntax" => excluded.contains(&Excluded::Syntax),
                        "calls" => excluded.contains(&Excluded::Calls),
                        _ => false,
                    })
            })
            .filter_map(|rel| {
                let index = (rel.to as usize).checked_sub(snapshot.tables.entities.len())?;
                snapshot.tables.externals.get(index)
            })
            .map(|ExternalRow { key, .. }| {
                // The first two components are the diff's escaped package identity.
                key.match_indices(':')
                    .nth(1)
                    .map(|(end, _)| key[..end].to_owned())
            })
            .collect::<Option<BTreeSet<_>>>()
    });
    let [Some(old), Some(new)] = packages else {
        return None;
    };

    Some(PackageChanges {
        added: new.difference(&old).cloned().collect(),
        removed: old.difference(&new).cloned().collect(),
    })
}

fn order(modules: &mut [ModuleNode], edges: &mut [ModuleEdge], grouped: bool) {
    let mut clusters = BTreeMap::new();
    let mut representative = Vec::with_capacity(modules.len());
    for (i, module) in modules.iter().enumerate() {
        let next = clusters.len();
        representative.push(if grouped {
            *clusters.entry(&module.cluster).or_insert(next)
        } else {
            i
        });
    }
    let count = if grouped {
        clusters.len()
    } else {
        modules.len()
    };
    let mut graph = vec![BTreeSet::new(); count];
    for edge in &*edges {
        let (from, to) = (
            representative[edge.from.0 as usize],
            representative[edge.to.0 as usize],
        );
        if edge.without_tests != [0; 2] && edge.policy != EdgePolicy::Violation && from != to {
            graph[from].insert(to);
        }
    }
    let levels = levels(&graph);
    for (i, module) in modules.iter_mut().enumerate() {
        module.layer = levels[representative[i]];
    }
    let mut layer_order = BTreeMap::<usize, Vec<usize>>::new();
    for (i, module) in modules.iter().enumerate() {
        layer_order.entry(module.layer).or_default().push(i);
    }
    let mut neighbors = vec![Vec::<(usize, u128)>::new(); modules.len()];
    for edge in edges {
        let (a, b) = (edge.from.0 as usize, edge.to.0 as usize);
        edge.reverse = modules[a].layer > modules[b].layer;
        if modules[a].layer != modules[b].layer && edge.policy != EdgePolicy::Violation {
            let weight = u128::from(edge.recorded[0].max(edge.recorded[1]));
            neighbors[a].push((b, weight));
            neighbors[b].push((a, weight));
        }
    }
    let mut positions = vec![0_usize; modules.len()];
    let set_positions = |positions: &mut [usize], indexes: &[usize]| {
        for (position, &id) in indexes.iter().enumerate() {
            positions[id] = position;
        }
    };
    for indexes in layer_order.values() {
        set_positions(&mut positions, indexes);
    }
    let sweep = |indexes: &mut Vec<usize>, positions: &mut [usize]| {
        indexes.sort_by_cached_key(|&id| {
            let (sum, weight) = neighbors[id]
                .iter()
                .fold((0, 0), |(sum, weight), &(other, n)| {
                    (sum + positions[other] as u128 * n, weight + n)
                });
            let score = (sum * 1_000_000)
                .checked_div(weight)
                .unwrap_or(positions[id] as u128 * 1_000_000);
            (&modules[id].cluster, score, id)
        });
        set_positions(positions, indexes);
    };
    for indexes in layer_order.values_mut() {
        sweep(indexes, &mut positions);
    }
    for indexes in layer_order.values_mut().rev() {
        sweep(indexes, &mut positions);
    }
    for (id, module) in modules.iter_mut().enumerate() {
        module.ordinal = positions[id];
    }
}

fn levels(graph: &[BTreeSet<usize>]) -> Vec<usize> {
    let mut reverse = vec![Vec::new(); graph.len()];
    for (from, next) in graph.iter().enumerate() {
        for &to in next {
            reverse[to].push(from);
        }
    }
    let mut finished = Vec::new();
    let mut visited = vec![false; graph.len()];
    for start in 0..graph.len() {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        let mut stack = vec![(start, graph[start].iter())];
        while let Some((id, next)) = stack.last_mut() {
            if let Some(&to) = next.next() {
                if !visited[to] {
                    visited[to] = true;
                    stack.push((to, graph[to].iter()));
                }
            } else {
                finished.push(*id);
                stack.pop();
            }
        }
    }
    let mut component = vec![None; graph.len()];
    let mut components = 0;
    for start in finished.into_iter().rev() {
        if component[start].is_some() {
            continue;
        }
        component[start] = Some(components);
        let mut stack = vec![start];
        while let Some(node) = stack.pop() {
            for &previous in &reverse[node] {
                if component[previous].is_none() {
                    component[previous] = Some(components);
                    stack.push(previous);
                }
            }
        }
        components += 1;
    }
    let component: Vec<_> = component.into_iter().flatten().collect();
    let mut distance = vec![0; components];
    let mut successors = vec![BTreeSet::new(); components];
    for (from, edges) in graph.iter().enumerate() {
        for &to in edges {
            if component[from] != component[to] {
                successors[component[from]].insert(component[to]);
            }
        }
    }
    // Kosaraju discovers components in topological order.
    for from in (0..components).rev() {
        distance[from] = successors[from]
            .iter()
            .map(|&to| distance[to] + 1)
            .max()
            .unwrap_or_default();
    }
    let deepest = distance.iter().copied().max().unwrap_or_default();
    component
        .into_iter()
        .map(|c| deepest - distance[c])
        .collect()
}
