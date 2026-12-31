use std::collections::{BTreeMap, BTreeSet};

use gosanja_core::validate::ReadSnapshot;
use gosanja_schema::position::Range;
use gosanja_schema::snapshot::{GapKind, GapRow, Layer, LayerState, RelationRow, Scope};
use gosanja_structure_graph::Edge;

use super::evidence::{Location, Notice};
use super::policy::{GroupBy, Kind, Policy, Rule, matches_path};

mod coverage;
mod edges;
mod entities;
mod test_code;
pub(super) mod workspace;

use coverage::{add_coverage, scope_for, scope_overlaps};
use edges::add_edges;
pub(super) use entities::definition_paths;
use entities::{index_entities, workspace_membership};
use test_code::TestCode;
use workspace::Observations;

pub(super) type Pair = (usize, usize);

#[derive(Debug, Default)]
pub(super) struct Impact {
    pub incident: BTreeSet<usize>,
    pub outgoing: BTreeSet<usize>,
    pub pairs: BTreeSet<Pair>,
    pub scope_unavailable: bool,
}

impl Impact {
    pub fn broad(&self, pair: Pair) -> bool {
        self.scope_unavailable || self.names(pair)
    }

    /// Whether the doubt is about an end of this direction and not about the whole snapshot.
    pub fn names(&self, (from, to): Pair) -> bool {
        self.incident.contains(&from)
            || self.incident.contains(&to)
            || self.outgoing.contains(&from)
    }

    pub fn contains(&self, pair: Pair) -> bool {
        self.broad(pair) || self.pairs.contains(&pair)
    }
}

#[derive(Debug)]
pub(super) struct Graph<'a> {
    pub nodes: Vec<&'a str>,
    pub files: BTreeMap<&'a str, Vec<usize>>,
    file_owners: BTreeMap<&'a str, &'a str>,
    pub scopes: Vec<&'a Scope>,
    pub edges: BTreeMap<Pair, Edge<'a>>,
    pub impact: Impact,
    tests: TestCode<'a>,
    test_classification: Impact,
    pub notices: Vec<Notice<'a>>,
    gap_rows: BTreeMap<(Option<&'a str>, Option<&'a str>, GapKind), usize>,
    pub excluded_files: usize,
    pub workspace: Option<Observations<'a>>,
    pub package_files: Option<Vec<BTreeSet<&'a str>>>,
}

impl<'a> Graph<'a> {
    fn file_owner(&self, path: &str) -> Option<&'a str> {
        self.file_owners
            .get(path)
            .copied()
            .or_else(|| scope_for(&self.scopes, path).map(Scope::identity))
    }

    pub fn notice(
        &mut self,
        reason: &'a str,
        path: Option<&'a str>,
        groups: &[usize],
        record: Option<(&'static str, usize)>,
    ) {
        self.notices.push(Notice {
            reason,
            scope_id: path.and_then(|file| self.file_owners.get(file).copied()),
            path,
            line: None,
            gap: None,
            layer: None,
            code: None,
            occurrences: None,
            groups: groups.iter().map(|&id| self.nodes[id]).collect(),
            held: record.is_some(),
            record,
        });
    }

    pub fn gap_counts(
        &self,
        focus: Option<(&BTreeSet<&str>, &BTreeSet<&str>)>,
        policy: &Policy,
        by: GroupBy,
    ) -> BTreeMap<GapKind, usize> {
        let scopes: BTreeSet<_> = focus
            .map(|(_, files)| files)
            .into_iter()
            .flatten()
            .filter_map(|file| self.file_owner(file))
            .collect();
        let mut counts = BTreeMap::new();
        for (&(file, scope, gap), count) in &self.gap_rows {
            if focus.is_none_or(|(groups, files)| match file {
                Some(file) => {
                    files.contains(file)
                        || !self.files.contains_key(file)
                            && group_ids(&self.nodes, policy, by, file)
                                .iter()
                                .any(|&id| groups.contains(self.nodes[id]))
                }
                None => scope.is_none_or(|scope| scopes.contains(scope)),
            }) {
                *counts.entry(gap).or_default() += count;
            }
        }
        counts
    }

    /// Doubts every direction of the groups. What a file defines can be missing as well as what
    /// it refers to.
    fn uncertain_file(&mut self, groups: &[usize]) {
        if groups.is_empty() {
            self.impact.scope_unavailable = true;
        } else {
            self.impact.incident.extend(groups);
        }
    }

    pub fn evidence_held(&self, pair: Pair) -> bool {
        self.impact.contains(pair)
            || self.test_classification.contains(pair)
            || self
                .workspace
                .as_ref()
                .is_some_and(|workspace| workspace.has_missing_site(pair))
    }

    /// Whether the snapshot was made without a layer that the rule needs.
    pub fn lacks_a_layer(&self) -> bool {
        let mut notes = self.notices.iter();
        notes.any(|note| note.reason == "required-layer-unavailable")
    }

    pub fn is_test_file(&self, path: &str) -> bool {
        self.tests.file(path)
    }

    /// Whether a direction, or one reference in it, may be test code that nothing says is, under
    /// a rule for which that decides.
    pub fn may_be_test(
        &self,
        pair: Pair,
        rule: &Rule,
        test: bool,
        reference: Option<(&RelationRow, &str)>,
    ) -> bool {
        pair.0 != pair.1
            && !test
            && (self.test_classification.contains(pair)
                || reference.is_some_and(|(relation, file)| self.tests.unsure(relation, file)))
            && (rule.exclude_tests
                || rule.permits(self.nodes[pair.0], self.nodes[pair.1], true)
                    && !rule.permits(self.nodes[pair.0], self.nodes[pair.1], false))
    }

    pub fn hold_test_classification(&mut self, pair: Pair, site: Location<'a>) {
        if self.impact.pairs.insert(pair) {
            self.notices.push(Notice {
                reason: "test-classification-unavailable",
                scope_id: self.file_owners.get(site.file).copied(),
                path: Some(site.file),
                line: Some(site.line),
                gap: None,
                layer: None,
                code: None,
                occurrences: None,
                groups: vec![self.nodes[pair.0], self.nodes[pair.1]],
                held: true,
                record: None,
            });
        }
    }
}

fn group_ids(nodes: &[&str], policy: &Policy, by: GroupBy, path: &str) -> Vec<usize> {
    if by == GroupBy::File {
        return nodes.binary_search(&path).into_iter().collect();
    }
    let mut groups: Vec<_> = policy
        .modules
        .iter()
        .filter(|module| module.contains(path))
        .filter_map(|module| nodes.binary_search(&module.name.as_str()).ok())
        .collect();
    groups.sort_unstable();
    groups
}

// A file has one list of excluded regions for each build that indexed it.
pub(super) type Observed<'a> = BTreeMap<&'a str, Vec<Vec<Range>>>;

pub(super) fn constraint(gap: &GapRow) -> bool {
    gap.gap == GapKind::SkippedFile
        && gap.layer == Some(Layer::Base)
        && gap.code.as_deref() == Some("build-constraint")
}

pub(super) fn layer_present(scope: &Scope, layer: Layer) -> bool {
    let layers = &scope.layers;
    let state = match layer {
        Layer::Base => layers.base,
        Layer::Syntax => layers.syntax,
        Layer::Calls => layers.calls,
        Layer::Build => layers.build,
        Layer::Unknown => LayerState::Unknown,
    };
    state == LayerState::Present
}

// Other builds can establish that an excluded document was checked. They
// supply neither nodes nor edges to this build's dependency graph.
#[derive(Clone, Copy)]
pub(super) struct Source<'a> {
    pub snapshot: &'a ReadSnapshot,
    pub observed: Option<&'a Observed<'a>>,
}

impl<'a> From<&'a ReadSnapshot> for Source<'a> {
    fn from(snapshot: &'a ReadSnapshot) -> Self {
        Self {
            snapshot,
            observed: None,
        }
    }
}

impl Source<'_> {
    fn covered(self, gap: &GapRow) -> bool {
        constraint(gap)
            && gap
                .file
                .as_deref()
                .and_then(|path| self.observed?.get(path))
                .is_some_and(|builds| {
                    builds.iter().any(|excluded| {
                        gap.range.is_none_or(|range| {
                            !excluded.iter().any(|other| {
                                range.start() < other.end() && other.start() < range.end()
                            })
                        })
                    })
                })
    }
}

pub(super) fn build<'a>(
    source: Source<'a>,
    policy: &'a Policy,
    rule: &Rule,
    current: bool,
    record_membership: bool,
) -> Graph<'a> {
    let snapshot = source.snapshot;
    let entities = snapshot
        .entities
        .iter()
        .map(|(_, entity)| (entity.key.as_str(), entity))
        .collect();
    let tests = TestCode::new(snapshot, rule, &entities);
    let graph_files: Vec<_> = snapshot
        .files
        .iter()
        .filter(|(_, file)| policy.scope.contains(&file.path))
        .map(|(_, file)| file.path.as_str())
        .collect();
    let nodes: BTreeSet<_> = if rule.group_by == GroupBy::File {
        graph_files
            .iter()
            .copied()
            .chain(snapshot.gaps.iter().filter_map(|(_, gap)| {
                gap.file.as_deref().filter(|file| {
                    gap.explains_missing_document()
                        && !source.covered(gap)
                        && !(policy.scope.selected_builds_only && constraint(gap))
                        && policy.scope.contains(file)
                        && !(rule.exclude_tests && tests.file(file))
                })
            }))
            .collect()
    } else {
        policy
            .modules
            .iter()
            .map(|module| module.name.as_str())
            .collect()
    };
    let nodes: Vec<_> = nodes.into_iter().collect();
    let manifest = snapshot
        .manifest
        .as_ref()
        .expect("checked snapshot has a manifest");
    let scopes = manifest
        .scopes
        .iter()
        .filter(|scope| {
            policy
                .scope
                .include
                .iter()
                .any(|path| scope_overlaps(path, &scope.path))
                && !policy.scope.exclude.iter().any(|path| {
                    path == "."
                        || path.ends_with('/') && matches_path(path, &format!("{}/", scope.path))
                })
        })
        .collect();
    let excluded_files = snapshot.files.len() - graph_files.len();
    let mut graph = Graph {
        files: graph_files
            .into_iter()
            .map(|file| (file, group_ids(&nodes, policy, rule.group_by, file)))
            .collect(),
        nodes,
        scopes,
        file_owners: if manifest.is_composite() {
            snapshot
                .files
                .iter()
                .filter_map(|(_, file)| Some((file.path.as_str(), file.scope.as_deref()?)))
                .collect()
        } else {
            BTreeMap::new()
        },
        edges: BTreeMap::new(),
        impact: Impact::default(),
        tests,
        test_classification: Impact::default(),
        notices: Vec::new(),
        gap_rows: BTreeMap::new(),
        excluded_files,
        workspace: None,
        package_files: None,
    };
    let index = index_entities(&graph, snapshot, policy, rule, entities);
    add_coverage(&mut graph, source, policy, rule, current, &index);
    add_edges(&mut graph, snapshot, policy, rule, &index);
    if record_membership && rule.group_by == GroupBy::WorkspacePackage {
        graph.package_files = Some(workspace_membership(&graph, snapshot, rule, &index));
    }
    if rule.group_by == GroupBy::WorkspacePackage && rule.kind != Kind::NoCycleRegression {
        let observations = Observations::collect(&mut graph, snapshot, policy, rule, &index);
        if rule.kind == Kind::NoCycles {
            // A reference to a package that has no place yet can close a cycle.
            graph.impact.pairs.extend(observations.unplaced());
        }
        graph.workspace = Some(observations);
    }
    graph
}
