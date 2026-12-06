mod detail;
mod inventory;

use std::collections::{BTreeMap, BTreeSet};

use gosanja_schema::{
    diff::coverage::ScopeIdentity,
    snapshot::{Layer, LayerState, Scope as CaptureScope, scope_contains_file},
};

use crate::coverage::layer_state;

use super::references::directory;
use crate::PageRequest;

use super::{
    Cycle, CycleCounts, FanIn, ReferenceBasis, Selection, SummaryError, SummaryPage, SummaryView,
};

pub use detail::{CycleGroupChange, CycleSide, FanInGrowth};
pub use inventory::{InventoryChanges, InventoryGroup, InventoryItem, InventoryModule};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComparisonIssue<'a> {
    SnapshotSchema,
    Tool,
    Selection,
    CaptureScope {
        path: &'a str,
        adapter: Option<&'a str>,
    },
    Adapter {
        path: &'a str,
        adapter: Option<&'a str>,
    },
    Indexer {
        path: &'a str,
        adapter: Option<&'a str>,
    },
    Layer {
        path: &'a str,
        adapter: Option<&'a str>,
        layer: Layer,
        previous: LayerState,
        current: LayerState,
    },
    ReferenceBasis,
    PolicyModules,
    PolicyRule,
    PolicyCoverage,
}

/// Both observations remain available even when the capture basis differs.
#[derive(Debug)]
pub struct Figure<'a, T> {
    pub previous: T,
    pub current: T,
    pub issues: Vec<ComparisonIssue<'a>>,
}

impl<T> Figure<'_, T> {
    #[must_use]
    pub fn comparable(&self) -> bool {
        self.issues.is_empty()
    }
}

#[derive(Debug)]
pub struct SetChange<T> {
    pub added: Vec<T>,
    pub removed: Vec<T>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct DirectionName<'a> {
    pub from: &'a str,
    pub to: &'a str,
}

#[derive(Debug)]
pub struct DirectionChange<'a> {
    pub observed: Figure<'a, usize>,
    pub changes: Option<SetChange<DirectionName<'a>>>,
    /// Observed file pairs for which a declared module could not be chosen.
    pub unplaced: Figure<'a, usize>,
}

#[derive(Debug, Clone)]
pub struct ChangeRows<T>(Vec<T>);

impl<T: Clone> ChangeRows<T> {
    /// Gets a page of changes in canonical query order.
    ///
    /// # Errors
    /// Returns an error if the page request is invalid.
    pub fn page(&self, request: PageRequest) -> Result<SummaryPage<T>, SummaryError> {
        SummaryPage::from_slice(&self.0, request)
    }
}

#[derive(Debug)]
pub struct Comparison<'a> {
    pub files: Figure<'a, usize>,
    pub definitions: Figure<'a, usize>,
    pub cycles: Figure<'a, CycleCounts>,
    pub cycle_files: Option<SetChange<&'a str>>,
    pub cycle_groups: Option<ChangeRows<CycleGroupChange<'a>>>,
    pub gaps: Figure<'a, usize>,
    pub file_fan_in: Figure<'a, Vec<FanIn<'a>>>,
    pub file_fan_in_growth: Option<ChangeRows<FanInGrowth<'a>>>,
    pub inventory: Option<InventoryChanges<'a>>,
    pub module_fan_in: Figure<'a, Vec<FanIn<'a>>>,
    pub directory_directions: DirectionChange<'a>,
    pub module_directions: DirectionChange<'a>,
}

impl<'summary, 'snapshot> SummaryView<'summary, 'snapshot> {
    /// Views restricted to scopes whose base facts are recorded on both sides,
    /// with the omitted owners. An empty intersection has no comparison basis.
    #[must_use]
    pub fn shared_capture<'a>(
        &'a self,
        current: &'a Self,
    ) -> Option<([Self; 2], BTreeSet<ScopeIdentity<'a>>)> {
        let sides = [self, current];
        if !sides
            .iter()
            .any(|view| view.summary.graph.snapshot.manifest().is_composite())
        {
            return None;
        }
        let declared = sides.map(|view| view.capture_scopes(false, true));
        let common: BTreeSet<_> = declared[0]
            .iter()
            .filter_map(|(identity, scope)| {
                (scope.layers.base == LayerState::Present
                    && declared[1]
                        .get(identity)
                        .is_some_and(|other| other.layers.base == LayerState::Present))
                .then_some(*identity)
            })
            .collect();
        let omitted: BTreeSet<_> = declared
            .iter()
            .flat_map(|scopes| scopes.keys().copied())
            .filter(|scope| !common.contains(scope))
            .collect();
        if common.is_empty() || omitted.is_empty() {
            return None;
        }
        let restricted = sides.map(|view| {
            let snapshot = view.summary.graph.snapshot;
            let kept: BTreeSet<_> = snapshot
                .manifest()
                .scopes
                .iter()
                .enumerate()
                .filter_map(|(id, scope)| {
                    common.contains(&ScopeIdentity::from(scope)).then_some(id)
                })
                .collect();
            Self {
                summary: view.summary,
                members: view
                    .members
                    .iter()
                    .copied()
                    .filter(|&node| {
                        snapshot
                            .file_scope(view.summary.path(node))
                            .is_some_and(|owner| kept.contains(&owner))
                    })
                    .collect(),
                selection: view.selection.clone(),
                filter: view.filter,
                capture_filter: Some(kept),
            }
        });
        Some((restricted, omitted))
    }

    /// Compares separately loaded snapshots or scopes without a diff artifact.
    #[must_use]
    pub fn compare<'a>(&'a self, current: &'a SummaryView<'_, '_>) -> Comparison<'a> {
        let previous_counts = self.counts();
        let current_counts = current.counts();
        let (previous_cycles, previous_groups) = self.cycle_figures();
        let (current_cycles, current_groups) = current.cycle_figures();

        let capture_issues = self.capture_issues(current, &[Layer::Base], false);
        let gap_issues = self.capture_issues(
            current,
            &[Layer::Base, Layer::Syntax, Layer::Calls, Layer::Build],
            false,
        );
        let graph_issues = self.reference_issues(current, false, false);
        let fan_in_issues = self.reference_issues(current, true, false);
        let mut module_issues = graph_issues.clone();
        let mut module_fan_in_issues = fan_in_issues.clone();
        let previous_modules = self
            .summary
            .modules
            .iter()
            .map(|(name, module)| (name, &module.declaration));
        let current_modules = current
            .summary
            .modules
            .iter()
            .map(|(name, module)| (name, &module.declaration));
        if self.summary.modules.is_empty() || !previous_modules.eq(current_modules) {
            module_issues.push(ComparisonIssue::PolicyModules);
            module_fan_in_issues.push(ComparisonIssue::PolicyModules);
        }
        let previous_fan_in = self.file_fan_in_rows();
        let current_fan_in = current.file_fan_in_rows();
        let file_fan_in_growth = fan_in_issues.is_empty().then(|| {
            ChangeRows(detail::fan_in_growth(
                self,
                &previous_fan_in,
                &current_fan_in,
            ))
        });
        let cycle_files = |groups: &[Cycle<'a, '_>]| {
            groups
                .iter()
                .flat_map(Cycle::files)
                .collect::<BTreeSet<_>>()
        };
        Comparison {
            inventory: capture_issues
                .is_empty()
                .then(|| inventory::compare(self, current)),
            files: figure(
                previous_counts.files,
                current_counts.files,
                capture_issues.clone(),
            ),
            definitions: figure(
                previous_counts.definitions,
                current_counts.definitions,
                capture_issues,
            ),
            cycles: figure(previous_cycles, current_cycles, graph_issues.clone()),
            cycle_files: graph_issues.is_empty().then(|| {
                changes(
                    &cycle_files(&previous_groups),
                    &cycle_files(&current_groups),
                )
            }),
            cycle_groups: graph_issues.is_empty().then(|| {
                ChangeRows(detail::cycle_group_changes(
                    &previous_groups,
                    &current_groups,
                ))
            }),
            gaps: figure(self.gaps().count(), current.gaps().count(), gap_issues),
            file_fan_in: figure(previous_fan_in, current_fan_in, fan_in_issues),
            file_fan_in_growth,
            module_fan_in: figure(
                self.module_fan_in_rows(),
                current.module_fan_in_rows(),
                module_fan_in_issues,
            ),
            directory_directions: direction_change(
                self.direction_names(false),
                current.direction_names(false),
                graph_issues,
            ),
            module_directions: direction_change(
                self.direction_names(true),
                current.direction_names(true),
                module_issues,
            ),
        }
    }

    fn cycle_figures(&self) -> (CycleCounts, Vec<Cycle<'summary, 'snapshot>>) {
        let (participating_files, groups) = self.components();
        let counts = CycleCounts::from_groups(participating_files, &groups);
        let cycles = groups
            .into_iter()
            .map(|members| Cycle {
                summary: self.summary,
                members,
                filter: self.filter,
            })
            .collect();
        (counts, cycles)
    }

    fn direction_names(&self, modules: bool) -> (BTreeSet<DirectionName<'_>>, usize) {
        let mut directions = BTreeSet::new();
        let mut unplaced = 0;
        let unique_modules = modules.then(|| {
            let mut result = BTreeMap::new();
            for (name, members) in &self.summary.modules {
                for &node in &members.files {
                    result
                        .entry(node)
                        .and_modify(|name| *name = None)
                        .or_insert(Some(name.as_str()));
                }
            }
            result
        });
        for pair in self.internal_pairs() {
            let direction = |node| {
                if let Some(modules) = &unique_modules {
                    modules.get(&node).copied().flatten()
                } else {
                    Some(directory(self.summary.path(node)))
                }
            };
            match (direction(pair.from), direction(pair.to)) {
                (Some(from), Some(to)) if from != to => {
                    directions.insert(DirectionName { from, to });
                }
                (None, _) | (_, None) => unplaced += 1,
                _ => {}
            }
        }
        (directions, unplaced)
    }

    fn same_selection(&self, current: &SummaryView<'_, '_>) -> bool {
        self.selection == current.selection
            && match &self.selection {
                Selection::PolicyModule(name) => {
                    self.summary.modules[name].declaration
                        == current.summary.modules[name].declaration
                }
                _ => true,
            }
    }

    fn capture_scopes(
        &self,
        all: bool,
        composite: bool,
    ) -> BTreeMap<ScopeIdentity<'_>, &CaptureScope> {
        let snapshot = self.summary.graph.snapshot;
        let scopes = &snapshot.manifest.scopes;
        let key = |scope| {
            let mut key = ScopeIdentity::from(scope);
            if !composite {
                key.adapter = None;
            }
            (key, scope)
        };
        if let Some(kept) = &self.capture_filter {
            return kept.iter().map(|&index| key(&scopes[index])).collect();
        }
        if all
            || self.selection == Selection::Snapshot
            || matches!(&self.selection, Selection::Directory(path) if path == ".")
        {
            return scopes.iter().map(key).collect();
        }
        if composite {
            let mut picked: BTreeSet<_> = self
                .members
                .iter()
                .filter_map(|&node| snapshot.file_scope(self.summary.path(node)))
                .collect();
            if let Selection::Directory(directory) = &self.selection {
                picked.extend(scopes.iter().enumerate().filter_map(|(index, scope)| {
                    (scope.path == *directory
                        || scope.layers.base != LayerState::Present
                            && (scope_contains_file(&scope.path, directory)
                                || scope_contains_file(directory, &scope.path)))
                    .then_some(index)
                }));
            }
            return picked
                .into_iter()
                .map(|index| key(&scopes[index]))
                .collect();
        }
        if let Selection::Directory(directory) = &self.selection
            && self.members.is_empty()
        {
            return snapshot
                .scope_index(directory)
                .or_else(|| snapshot.file_scope(directory))
                .into_iter()
                .map(|id| key(&scopes[id]))
                .collect();
        }
        self.members
            .iter()
            .filter_map(|&node| snapshot.file_scope(self.summary.path(node)))
            .map(|id| key(&scopes[id]))
            .collect()
    }

    pub(super) fn uses_snapshot_test_files(&self, current: &SummaryView<'_, '_>) -> bool {
        [self.basis(), current.basis()].contains(&ReferenceBasis::SnapshotTestFiles)
    }

    pub(super) fn reference_issues<'a>(
        &'a self,
        current: &'a SummaryView<'_, '_>,
        all: bool,
        compare_site_test_flags: bool,
    ) -> Vec<ComparisonIssue<'a>> {
        // Syntax bodies can change the owner or presence of a base reference.
        let layers: &[_] = if compare_site_test_flags || self.uses_snapshot_test_files(current) {
            &[Layer::Base, Layer::Syntax, Layer::Build]
        } else {
            &[Layer::Base, Layer::Syntax]
        };
        let mut issues = self.capture_issues(current, layers, all);
        if self.basis() != current.basis() {
            issues.push(ComparisonIssue::ReferenceBasis);
        }
        issues
    }

    pub(super) fn capture_issues<'a>(
        &'a self,
        current: &'a SummaryView<'_, '_>,
        layers: &[Layer],
        all: bool,
    ) -> Vec<ComparisonIssue<'a>> {
        let previous_manifest = self.summary.graph.snapshot.manifest();
        let current_manifest = current.summary.graph.snapshot.manifest();
        let mut issues = Vec::new();
        let scoped = previous_manifest.is_composite() || current_manifest.is_composite();
        if !scoped && previous_manifest.schema != current_manifest.schema {
            issues.push(ComparisonIssue::SnapshotSchema);
        }
        if previous_manifest.tool != current_manifest.tool {
            issues.push(ComparisonIssue::Tool);
        }
        if !self.same_selection(current) {
            issues.push(ComparisonIssue::Selection);
        }
        let previous = self.capture_scopes(all, scoped);
        let current = current.capture_scopes(all, scoped);
        let paths: BTreeSet<_> = previous.keys().chain(current.keys()).copied().collect();
        for key in paths {
            let path = key.path;
            let adapter = key.adapter;
            let (Some(previous), Some(current)) = (previous.get(&key), current.get(&key)) else {
                issues.push(ComparisonIssue::CaptureScope { path, adapter });
                continue;
            };
            if previous.adapter != current.adapter {
                issues.push(ComparisonIssue::Adapter { path, adapter });
            }
            if previous.indexers != current.indexers {
                issues.push(ComparisonIssue::Indexer { path, adapter });
            }
            for &layer in layers {
                let before = layer_state(previous.layers, layer);
                let after = layer_state(current.layers, layer);
                if before != after || layer == Layer::Base && before != LayerState::Present {
                    issues.push(ComparisonIssue::Layer {
                        path,
                        adapter,
                        layer,
                        previous: before,
                        current: after,
                    });
                }
            }
        }
        issues
    }
}

fn figure<T>(previous: T, current: T, issues: Vec<ComparisonIssue<'_>>) -> Figure<'_, T> {
    Figure {
        previous,
        current,
        issues,
    }
}

fn changes<T: Copy + Ord>(previous: &BTreeSet<T>, current: &BTreeSet<T>) -> SetChange<T> {
    SetChange {
        added: current.difference(previous).copied().collect(),
        removed: previous.difference(current).copied().collect(),
    }
}

fn direction_change<'a>(
    (previous, previous_unplaced): (BTreeSet<DirectionName<'a>>, usize),
    (current, current_unplaced): (BTreeSet<DirectionName<'a>>, usize),
    issues: Vec<ComparisonIssue<'a>>,
) -> DirectionChange<'a> {
    DirectionChange {
        observed: figure(previous.len(), current.len(), issues.clone()),
        changes: issues.is_empty().then(|| changes(&previous, &current)),
        unplaced: figure(previous_unplaced, current_unplaced, issues),
    }
}
