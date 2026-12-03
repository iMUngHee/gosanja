use std::collections::{BTreeMap, BTreeSet};

use crate::index::Relation;
use crate::load::valid_path;
use crate::{LoadError, LoadErrorKind};
use gosanja_schema::diff::{EntityCounts, Excluded};
use gosanja_schema::snapshot::{EntityRow, ExternalRow, Rel};
use gosanja_structure_graph::{LayoutEdge, Placement, Reference, SiteBasis, order, project};

pub use gosanja_structure_graph::ModuleRule;

use super::impact::{SideEvidence, placement_files};
use super::load::Pair;
use super::{
    DiffQueryError, EntityChange, PackageChanges, Tags, TestView, VisibilityCounts, record_count,
};

/// A handle local to one immutable diff model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModuleId(pub u32);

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

impl Graph {
    pub fn build(
        sides: &[SideEvidence<'_>; 2],
        profile: &ModuleProfile,
    ) -> Result<Self, LoadError> {
        let placement = Placement::new(&profile.rules, valid_path)
            .map_err(|_| profile_error("invalid or duplicate module rule"))?;
        let mapped = sides.each_ref().map(|side| {
            side.snapshot
                .tables
                .files
                .iter()
                .map(|file| placement.module(&file.path, &side.snapshot.manifest.scopes[0].path))
                .collect::<Vec<_>>()
        });
        let names: BTreeSet<_> = mapped.iter().flatten().copied().collect();
        let ids = names
            .into_iter()
            .enumerate()
            .map(|(i, (cluster, module))| {
                u32::try_from(i)
                    .map(|id| ((cluster, module), ModuleId(id)))
                    .map_err(|_| profile_error("too many module handles"))
            })
            .collect::<Result<BTreeMap<_, _>, _>>()?;
        if let Some(allowed) = &profile.allowed_dependencies {
            let clusters: BTreeSet<_> = profile
                .rules
                .iter()
                .map(|rule| rule.cluster.as_str())
                .chain(ids.keys().map(|&(cluster, _)| cluster))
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
                path: path.to_owned(),
                cluster: cluster.to_owned(),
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
        order_modules(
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
            let references = snapshot
                .relations
                .iter()
                .filter(|relation| relation.rel == Rel::Ref)
                .filter_map(|relation| {
                    let target = relation.to as usize;
                    let entity = snapshot.tables.entities.get(target)?;
                    Some(Reference {
                        target_module: self
                            .assign_entity(i, target)
                            .map(|module| module.0 as usize),
                        target_kind: entity.kind.as_deref(),
                        sites: relation.sites.as_deref().unwrap_or_default(),
                        endpoint_is_test: relation_endpoints_are_test(side, relation),
                    })
                });
            let projection = project(references, SiteBasis::First, &[], false, |site| {
                let source = snapshot
                    .file_index(site.file())
                    .map(|file| self.file_modules[i][file].0 as usize);
                let test = side.site_is_test(site.file(), Some(site.range().start().0));
                (source, test)
            });
            self.unassigned[i] = [
                projection.unassigned.recorded,
                projection.unassigned.production,
            ];
            for ((from, to), edge) in projection.edges {
                if from != to {
                    let counts = edges
                        .entry((self.modules[from].id, self.modules[to].id))
                        .or_default();
                    counts.all[i] = u32::try_from(edge.counts.recorded)
                        .expect("at most one site per validated reference row");
                    counts.production[i] = u32::try_from(edge.counts.production)
                        .expect("at most one site per validated reference row");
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

fn relation_endpoints_are_test(side: &SideEvidence<'_>, relation: &Relation) -> bool {
    side.entities[relation.from as usize].is_some()
        || side
            .entities
            .get(relation.to as usize)
            .is_some_and(Option::is_some)
}

fn relation_is_test(side: &SideEvidence<'_>, relation: &Relation) -> bool {
    relation_endpoints_are_test(side, relation)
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

fn order_modules(modules: &mut [ModuleNode], edges: &mut [ModuleEdge], grouped: bool) {
    let clusters: Vec<_> = modules
        .iter()
        .map(|module| module.cluster.as_str())
        .collect();
    let layout_edges: Vec<_> = edges
        .iter()
        .map(|edge| {
            let allowed = edge.policy != EdgePolicy::Violation;
            LayoutEdge {
                from: edge.from.0 as usize,
                to: edge.to.0 as usize,
                layer_constraint: allowed && edge.without_tests != [0; 2],
                weight: allowed.then(|| edge.recorded[0].max(edge.recorded[1])),
            }
        })
        .collect();
    let layout = order(&clusters, &layout_edges, grouped);
    for (module, order) in modules.iter_mut().zip(layout) {
        module.layer = order.layer;
        module.ordinal = order.ordinal;
    }
    for edge in edges {
        edge.reverse = modules[edge.from.0 as usize].layer > modules[edge.to.0 as usize].layer;
    }
}
