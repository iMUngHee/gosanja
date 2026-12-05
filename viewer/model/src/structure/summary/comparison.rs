use std::collections::{BTreeMap, BTreeSet};

use gosanja_schema::snapshot::{Layer, LayerState, Scope as CaptureScope};

use crate::coverage::layer_state;

use super::references::directory;
use super::{CycleCounts, FanIn, ReferenceBasis, Selection, SummaryView};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComparisonIssue<'a> {
    SnapshotSchema,
    Tool,
    Selection,
    CaptureScope {
        path: &'a str,
    },
    Adapter {
        path: &'a str,
    },
    Indexer {
        path: &'a str,
    },
    Layer {
        path: &'a str,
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

#[derive(Debug)]
pub struct Comparison<'a> {
    pub files: Figure<'a, usize>,
    pub definitions: Figure<'a, usize>,
    pub cycles: Figure<'a, CycleCounts>,
    pub cycle_files: Option<SetChange<&'a str>>,
    pub gaps: Figure<'a, usize>,
    pub file_fan_in: Figure<'a, Vec<FanIn<'a>>>,
    pub module_fan_in: Figure<'a, Vec<FanIn<'a>>>,
    pub directory_directions: DirectionChange<'a>,
    pub module_directions: DirectionChange<'a>,
}

impl SummaryView<'_, '_> {
    /// Compares separately loaded snapshots or scopes without a diff artifact.
    #[must_use]
    pub fn compare<'a>(&'a self, current: &'a SummaryView<'_, '_>) -> Comparison<'a> {
        let previous_counts = self.counts();
        let current_counts = current.counts();
        let (previous_cycles, previous_cycle_files) = self.cycle_figures();
        let (current_cycles, current_cycle_files) = current.cycle_figures();

        let capture_issues = self.capture_issues(current, &[Layer::Base], false);
        let gap_issues = self.capture_issues(
            current,
            &[Layer::Base, Layer::Syntax, Layer::Calls, Layer::Build],
            false,
        );
        let mut reference_layers = vec![Layer::Base];
        if self.basis() == ReferenceBasis::SnapshotTestFiles
            || current.basis() == ReferenceBasis::SnapshotTestFiles
        {
            reference_layers.push(Layer::Build);
        }
        let mut graph_issues = self.capture_issues(current, &reference_layers, false);
        let mut fan_in_issues = self.capture_issues(current, &reference_layers, true);
        if self.basis() != current.basis() {
            graph_issues.push(ComparisonIssue::ReferenceBasis);
            fan_in_issues.push(ComparisonIssue::ReferenceBasis);
        }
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
        Comparison {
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
            cycle_files: graph_issues
                .is_empty()
                .then(|| changes(&previous_cycle_files, &current_cycle_files)),
            gaps: figure(self.gaps().count(), current.gaps().count(), gap_issues),
            file_fan_in: figure(
                self.file_fan_in_rows(),
                current.file_fan_in_rows(),
                fan_in_issues,
            ),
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

    fn cycle_figures(&self) -> (CycleCounts, BTreeSet<&str>) {
        let (participating_files, groups) = self.components();
        let files: BTreeSet<_> = groups
            .iter()
            .flatten()
            .map(|&node| self.summary.path(node))
            .collect();
        let counts = CycleCounts::from_groups(participating_files, &groups);
        (counts, files)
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

    fn capture_scopes(&self, all: bool) -> BTreeMap<&str, &CaptureScope> {
        let snapshot = self.summary.graph.snapshot;
        let scopes = &snapshot.manifest.scopes;
        if all
            || self.selection == Selection::Snapshot
            || matches!(&self.selection, Selection::Directory(path) if path == ".")
        {
            return scopes
                .iter()
                .map(|scope| (scope.path.as_str(), scope))
                .collect();
        }
        self.members
            .iter()
            .filter_map(|&node| snapshot.file_scope(self.summary.path(node)))
            .map(|id| (scopes[id].path.as_str(), &scopes[id]))
            .collect()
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
        if previous_manifest.schema != current_manifest.schema {
            issues.push(ComparisonIssue::SnapshotSchema);
        }
        if previous_manifest.tool != current_manifest.tool {
            issues.push(ComparisonIssue::Tool);
        }
        if !self.same_selection(current) {
            issues.push(ComparisonIssue::Selection);
        }
        let previous = self.capture_scopes(all);
        let current = current.capture_scopes(all);
        let paths: BTreeSet<_> = previous.keys().chain(current.keys()).copied().collect();
        for path in paths {
            let (Some(previous), Some(current)) = (previous.get(path), current.get(path)) else {
                issues.push(ComparisonIssue::CaptureScope { path });
                continue;
            };
            if previous.adapter != current.adapter {
                issues.push(ComparisonIssue::Adapter { path });
            }
            if previous.indexers != current.indexers {
                issues.push(ComparisonIssue::Indexer { path });
            }
            for &layer in layers {
                let before = layer_state(previous.layers, layer);
                let after = layer_state(current.layers, layer);
                if before != after || layer == Layer::Base && before != LayerState::Present {
                    issues.push(ComparisonIssue::Layer {
                        path,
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
