use std::collections::{BTreeMap, BTreeSet};

use gosanja_core::identity::{Parsed, escape_component, parse};
use gosanja_core::validate::ReadSnapshot;
use gosanja_schema::position::Site;
use gosanja_schema::snapshot::{EntityRow, GapKind, GapRow, Layer, LayerState, RelationRow, Scope};
use gosanja_structure_graph::{Edge, Reference, SiteBasis, project};
use serde::Serialize;

use super::policy::{GroupBy, Kind, Policy, Rule, TargetPlacement, matches_path};
use super::report::Location;
use super::workspace::Observations;

pub(super) type Pair = (usize, usize);

#[derive(Debug, Default)]
pub(super) struct Impact {
    pub incident: BTreeSet<usize>,
    pub outgoing: BTreeSet<usize>,
    pub pairs: BTreeSet<Pair>,
    pub scope_unavailable: bool,
}

impl Impact {
    pub fn broad(&self, (from, to): Pair) -> bool {
        self.scope_unavailable
            || self.incident.contains(&from)
            || self.incident.contains(&to)
            || self.outgoing.contains(&from)
    }

    pub fn contains(&self, pair: Pair) -> bool {
        self.broad(pair) || self.pairs.contains(&pair)
    }
}

#[derive(Debug, Serialize)]
pub(super) struct Notice<'a> {
    pub reason: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap: Option<GapKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<Layer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub occurrences: Option<u64>,
    pub groups: Vec<&'a str>,
    #[serde(skip)]
    pub held: bool,
    #[serde(skip)]
    pub record: Option<(&'static str, usize)>,
}

#[derive(Debug)]
pub(super) struct Graph<'a> {
    pub nodes: Vec<&'a str>,
    pub files: BTreeMap<&'a str, Vec<usize>>,
    pub scopes: Vec<&'a Scope>,
    pub edges: BTreeMap<Pair, Edge<'a>>,
    pub impact: Impact,
    test_classification: Impact,
    pub notices: Vec<Notice<'a>>,
    gap_rows: BTreeMap<(Option<&'a str>, Option<&'a str>, GapKind), usize>,
    pub excluded_files: usize,
    pub workspace: Option<Observations<'a>>,
}

impl<'a> Graph<'a> {
    pub fn notice(
        &mut self,
        reason: &'a str,
        path: Option<&'a str>,
        groups: &[usize],
        record: Option<(&'static str, usize)>,
    ) {
        self.notices.push(Notice {
            reason,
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
            .filter_map(|file| scope_for(&self.scopes, file).map(|scope| scope.path.as_str()))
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

    fn uncertain_file(&mut self, groups: &[usize], outgoing_only: bool) {
        if groups.is_empty() {
            self.impact.scope_unavailable = true;
        } else if outgoing_only {
            self.impact.outgoing.extend(groups);
        } else {
            self.impact.incident.extend(groups);
        }
    }

    pub fn test_classification_missing(&self, pair: Pair, rule: &Rule, test: bool) -> bool {
        pair.0 != pair.1
            && !test
            && self.test_classification.contains(pair)
            && (rule.exclude_tests
                || rule.permits(self.nodes[pair.0], self.nodes[pair.1], true)
                    && !rule.permits(self.nodes[pair.0], self.nodes[pair.1], false))
    }

    pub fn hold_test_classification(&mut self, pair: Pair, site: Location<'a>) {
        if self.impact.pairs.insert(pair) {
            self.notices.push(Notice {
                reason: "test-classification-unavailable",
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

fn scope_overlaps(selector: &str, scope: &str) -> bool {
    let dir = selector.strip_suffix('/');
    let selector = dir.unwrap_or(selector);
    let above = |prefix: &str, path: &str| {
        prefix == "."
            || prefix == path
            || path
                .strip_prefix(prefix)
                .is_some_and(|tail| tail.starts_with('/'))
    };
    above(scope, selector) || dir.is_some_and(|dir| above(dir, scope)) || selector == "."
}

fn scope_for<'a>(scopes: &[&'a Scope], path: &str) -> Option<&'a Scope> {
    scopes
        .iter()
        .copied()
        .filter(|scope| {
            scope.path == "."
                || scope.path == path
                || path
                    .strip_prefix(&scope.path)
                    .is_some_and(|tail| tail.starts_with('/'))
        })
        .max_by_key(|scope| scope.path.len())
}

fn scope_groups(graph: &Graph<'_>, scope: &str) -> Vec<usize> {
    graph
        .files
        .iter()
        .filter(|(file, _)| scope_for(&graph.scopes, file).is_some_and(|owner| owner.path == scope))
        .flat_map(|(_, ids)| ids.iter().copied())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn document_missing(gap: &GapRow) -> bool {
    matches!(
        gap.gap,
        GapKind::SourceUnavailable
            | GapKind::UndecodableDocument
            | GapKind::DocumentOutsideRoot
            | GapKind::UnknownFile
    ) || gap.gap == GapKind::SkippedFile && gap.layer == Some(Layer::Base)
}

pub(super) fn build<'a>(
    snapshot: &'a ReadSnapshot,
    policy: &'a Policy,
    rule: &Rule,
    current: bool,
) -> Graph<'a> {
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
                    document_missing(gap)
                        && policy.scope.contains(file)
                        && !(rule.exclude_tests && rule.test_site(file))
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
        edges: BTreeMap::new(),
        impact: Impact::default(),
        test_classification: Impact::default(),
        notices: Vec::new(),
        gap_rows: BTreeMap::new(),
        excluded_files,
        workspace: None,
    };
    add_coverage(&mut graph, snapshot, policy, rule, current);
    let index = index_entities(&graph, snapshot, policy, rule);
    add_edges(&mut graph, snapshot, policy, rule, &index);
    if rule.group_by == GroupBy::WorkspacePackage && rule.kind == Kind::AllowedDependencies {
        graph.workspace = Some(Observations::collect(
            &mut graph, snapshot, policy, rule, &index,
        ));
    }
    graph
}

fn add_coverage<'a>(
    graph: &mut Graph<'a>,
    snapshot: &'a ReadSnapshot,
    policy: &Policy,
    rule: &Rule,
    current: bool,
) {
    let mut assigned = BTreeSet::new();
    for (line, file) in &snapshot.files {
        let file = file.path.as_str();
        let Some(ids) = graph.files.get(file) else {
            continue;
        };
        assigned.extend(ids.iter().copied());
        if ids.len() != 1 && !(rule.exclude_tests && rule.test_site(file)) {
            let reason = if ids.is_empty() {
                "unassigned-file"
            } else {
                "overlapping-groups"
            };
            let ids = ids.clone();
            graph.impact.incident.extend(&ids);
            let record = (!ids.is_empty()).then_some(("files.jsonl", *line));
            graph.notice(reason, Some(file), &ids, record);
        }
    }
    if rule.group_by != GroupBy::File {
        for id in 0..graph.nodes.len() {
            if !assigned.contains(&id) {
                if current {
                    graph.impact.incident.insert(id);
                }
                graph.notice(
                    "empty-group",
                    None,
                    &[id],
                    current.then_some(("manifest.json", 1)),
                );
            }
        }
    }
    if graph.files.is_empty() || graph.scopes.is_empty() {
        graph.impact.scope_unavailable = true;
        graph.notice(
            "no-observed-files-in-scope",
            None,
            &[],
            Some(("manifest.json", 1)),
        );
    }
    let syntax_required = rule.test_attribute_pattern.is_some();
    for scope in graph.scopes.clone() {
        if scope.layers.base == LayerState::Present
            && (!syntax_required || scope.layers.syntax == LayerState::Present)
        {
            continue;
        }
        let groups = scope_groups(graph, &scope.path);
        graph.uncertain_file(&groups, false);
        if syntax_required && scope.layers.syntax != LayerState::Present {
            graph.test_classification.incident.extend(&groups);
            graph.test_classification.scope_unavailable |= groups.is_empty();
        }
        graph.notice(
            "required-layer-unavailable",
            Some(&scope.path),
            &groups,
            Some(("manifest.json", 1)),
        );
    }
    if snapshot.skipped > 0 {
        graph.impact.scope_unavailable = true;
        graph.notice(
            "snapshot-rows-skipped",
            None,
            &[],
            Some(("manifest.json", 1)),
        );
    }
    add_gap_coverage(graph, snapshot, policy, rule);
}

fn add_gap_coverage<'a>(
    graph: &mut Graph<'a>,
    snapshot: &'a ReadSnapshot,
    policy: &Policy,
    rule: &Rule,
) {
    let syntax_required = rule.test_attribute_pattern.is_some();
    let mut advisories = BTreeMap::new();
    for (row, gap) in &snapshot.gaps {
        let file = gap
            .file
            .as_deref()
            .or_else(|| gap.anchor.as_ref().map(|anchor| anchor.file.as_str()));
        if file.is_some_and(|file| !policy.scope.contains(file))
            || gap
                .scope
                .as_ref()
                .is_some_and(|path| !graph.scopes.iter().any(|scope| &scope.path == path))
        {
            continue;
        }
        *graph
            .gap_rows
            .entry((file, gap.scope.as_deref(), gap.gap))
            .or_default() += 1;
        let gap_in_tests = rule.exclude_tests && file.is_some_and(|file| rule.test_site(file));
        let syntax_loss = syntax_required
            && gap.layer == Some(Layer::Syntax)
            && matches!(gap.gap, GapKind::SkippedFile | GapKind::PositionOutOfRange);
        let position_loss =
            gap.gap == GapKind::PositionOutOfRange && matches!(gap.layer, None | Some(Layer::Base));
        let skipped = gap.gap == GapKind::UnknownValue
            && (matches!(gap.layer, None | Some(Layer::Base | Layer::Unknown))
                || syntax_required && gap.layer == Some(Layer::Syntax));
        let groups = if let Some(file) = file {
            group_ids(&graph.nodes, policy, rule.group_by, file)
        } else {
            gap.scope
                .as_deref()
                .map_or_else(Vec::new, |scope| scope_groups(graph, scope))
        };
        let prevents_judgment = !gap_in_tests
            && (file.is_none() || !groups.is_empty())
            && (document_missing(gap) || syntax_loss || position_loss || skipped);
        if prevents_judgment {
            graph.uncertain_file(&groups, position_loss);
            if syntax_loss || skipped && syntax_required {
                graph.test_classification.incident.extend(&groups);
                graph.test_classification.scope_unavailable |= groups.is_empty();
            }
        }
        let note = Notice {
            reason: if prevents_judgment {
                "missing-observation"
            } else {
                "observation-note"
            },
            path: file.or(gap.scope.as_deref()),
            line: gap
                .range
                .map(|range| u64::from(range.start().0) + 1)
                .or_else(|| {
                    gap.anchor
                        .as_ref()
                        .filter(|anchor| file == Some(anchor.file.as_str()))
                        .map(|anchor| u64::from(anchor.line) + 1)
                }),
            gap: Some(gap.gap),
            layer: gap.layer,
            code: gap.code.as_deref(),
            groups: groups.iter().map(|&id| graph.nodes[id]).collect(),
            occurrences: None,
            held: prevents_judgment,
            record: prevents_judgment.then_some(("gaps.jsonl", *row)),
        };
        if prevents_judgment {
            graph.notices.push(note);
        } else if matches!(
            gap.gap,
            GapKind::UnresolvedModule
                | GapKind::LayerDiagnostic
                | GapKind::UnattributedReferences
                | GapKind::OverlappingBodies
                | GapKind::Unanchored
                | GapKind::PositionOutOfRange
                | GapKind::SourceUnavailable
                | GapKind::SkippedFile
        ) {
            let count = advisories
                .entry((gap.gap, gap.layer, gap.code.as_deref(), groups))
                .or_insert(note)
                .occurrences
                .get_or_insert(0);
            *count = count.saturating_add(gap.count.unwrap_or(1));
        }
    }
    graph.notices.extend(advisories.into_values());
}

fn definition_paths(entity: &EntityRow) -> impl Iterator<Item = &str> {
    entity
        .def
        .iter()
        .map(|def| def.file.as_str())
        .chain(entity.decls.iter().flatten().map(|decl| decl.file.as_str()))
}

pub(super) fn package_key(manager: &str, name: &str) -> String {
    format!("{}:{}", escape_component(manager), escape_component(name))
}

fn package_id(entity: &EntityRow, packages: &BTreeMap<String, usize>) -> Option<usize> {
    if let Some(raw) = entity.symbol.as_deref() {
        let Ok(Parsed::Global(symbol)) = parse(raw) else {
            return None;
        };
        let prefix = package_key(&symbol.manager, &symbol.package);
        return packages.get(&prefix).copied();
    }
    let (manager, rest) = entity.key.split_once(':')?;
    let (package, _) = rest.split_once(':')?;
    packages.get(&format!("{manager}:{package}")).copied()
}

fn test_entities<'a>(
    snapshot: &'a ReadSnapshot,
    rule: &Rule,
    entities: &BTreeMap<&'a str, &'a EntityRow>,
) -> BTreeSet<&'a str> {
    let attributes: BTreeSet<_> = snapshot
        .syntax
        .iter()
        .filter(|(_, row)| {
            rule.test_attribute_pattern.as_ref().is_some_and(|pattern| {
                row.attributes.iter().flatten().any(|attribute| {
                    let normalized: String =
                        attribute.chars().filter(|c| !c.is_whitespace()).collect();
                    pattern.is_match(&normalized)
                })
            })
        })
        .map(|(_, row)| row.key.as_str())
        .collect();
    let direct_test = |entity: &EntityRow| {
        attributes.contains(entity.key.as_str())
            || rule.test_entity_and_ancestors
                && definition_paths(entity).any(|path| rule.test_site(path))
    };
    entities
        .iter()
        .filter_map(|(&key, &entity)| {
            std::iter::successors(Some(entity), |row| {
                rule.test_entity_and_ancestors
                    .then(|| {
                        row.parent
                            .as_deref()
                            .and_then(|parent| entities.get(parent).copied())
                    })
                    .flatten()
            })
            .any(direct_test)
            .then_some(key)
        })
        .collect()
}

pub(super) struct EntityIndex<'a> {
    entities: BTreeMap<&'a str, &'a EntityRow>,
    pub tests: BTreeSet<&'a str>,
    pub packages: BTreeMap<String, usize>,
    pub packages_by_entity: BTreeMap<&'a str, usize>,
    members: BTreeMap<&'a str, Vec<&'a EntityRow>>,
    virtual_paths: BTreeMap<&'a str, BTreeSet<&'a str>>,
}

fn index_entities<'a>(
    graph: &Graph<'_>,
    snapshot: &'a ReadSnapshot,
    policy: &Policy,
    rule: &Rule,
) -> EntityIndex<'a> {
    let entities: BTreeMap<_, _> = snapshot
        .entities
        .iter()
        .map(|(_, entity)| (entity.key.as_str(), entity))
        .collect();
    let tests = test_entities(snapshot, rule, &entities);
    let packages: BTreeMap<_, _> = policy
        .modules
        .iter()
        .filter_map(|module| {
            let package = module.package.as_ref()?;
            let id = graph.nodes.binary_search(&module.name.as_str()).ok()?;
            Some((package_key(&package.manager, &package.name), id))
        })
        .collect();
    let packages_by_entity: BTreeMap<_, _> = if rule.group_by == GroupBy::WorkspacePackage {
        entities
            .iter()
            .filter_map(|(&key, entity)| package_id(entity, &packages).map(|id| (key, id)))
            .collect()
    } else {
        BTreeMap::new()
    };
    let mut members: BTreeMap<&str, Vec<&EntityRow>> = BTreeMap::new();
    for &entity in entities.values() {
        if let Some(group) = entity.member_of.as_deref() {
            members.entry(group).or_default().push(entity);
        }
    }
    let mut virtual_paths: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
    if rule.group_by != GroupBy::WorkspacePackage
        && rule.target_placement != TargetPlacement::DirectDefinition
    {
        for &entity in entities.values() {
            for path in definition_paths(entity) {
                let mut parent = entity.parent.as_deref();
                while let Some((key, container)) =
                    parent.and_then(|key| entities.get_key_value(key))
                {
                    if !container.r#virtual || !virtual_paths.entry(*key).or_default().insert(path)
                    {
                        break;
                    }
                    parent = container.parent.as_deref();
                }
            }
        }
    }
    EntityIndex {
        entities,
        tests,
        packages,
        packages_by_entity,
        members,
        virtual_paths,
    }
}

pub(super) fn selected_sites<'a>(
    rule: &Rule,
    relation: &'a RelationRow,
) -> impl Iterator<Item = &'a Site> + use<'a> {
    let limit = match SiteBasis::from(rule.reference_site) {
        SiteBasis::First => 1,
        SiteBasis::All => usize::MAX,
    };
    relation.sites.iter().flatten().take(limit)
}

type SiteNotices<'a> = BTreeMap<(&'a str, &'a str, BTreeSet<usize>), (u64, u64)>;

fn record_notice<'a>(
    notices: &mut SiteNotices<'a>,
    reason: &'a str,
    site: &'a Site,
    groups: BTreeSet<usize>,
) {
    let line = u64::from(site.range().start().0) + 1;
    let (first, count) = notices
        .entry((reason, site.file(), groups))
        .or_insert((line, 0));
    *first = (*first).min(line);
    *count += 1;
}

fn add_edges<'a>(
    graph: &mut Graph<'a>,
    snapshot: &'a ReadSnapshot,
    policy: &Policy,
    rule: &Rule,
    index: &EntityIndex<'a>,
) {
    let mut notices = BTreeMap::new();
    let mut discarded = BTreeSet::new();
    let mut references: BTreeMap<Option<usize>, Vec<Reference<'a>>> = BTreeMap::new();
    for (_, relation) in &snapshot.relations {
        if !rule.relations.contains(&relation.rel) {
            continue;
        }
        let Some(&target) = index.entities.get(relation.to.as_str()).filter(|target| {
            target
                .kind
                .as_ref()
                .is_none_or(|kind| !rule.exclude_target_kinds.contains(kind))
        }) else {
            continue;
        };
        let endpoint_test = index.tests.contains(relation.from.as_str())
            || index.tests.contains(relation.to.as_str());
        if rule.exclude_tests && endpoint_test {
            continue;
        }
        let package_source = index
            .packages_by_entity
            .get(relation.from.as_str())
            .copied();
        let Some(targets) = target_groups(graph, policy, rule, target, index) else {
            continue;
        };
        for site in selected_sites(rule, relation) {
            let file = site.file();
            if !policy.scope.contains(file) || rule.exclude_tests && rule.test_site(file) {
                continue;
            }
            let matches = &graph.files[file];
            if matches.is_empty() && package_source.is_none() {
                continue;
            }
            if rule.target_placement == TargetPlacement::DirectDefinition && target.def.is_none() {
                if discarded.insert((file, target.key.as_str())) {
                    record_notice(
                        &mut notices,
                        "no-direct-definition",
                        site,
                        matches.iter().copied().collect(),
                    );
                }
                continue;
            }
            let source = if rule.group_by == GroupBy::WorkspacePackage {
                package_source
            } else {
                matches.first().copied().filter(|_| matches.len() == 1)
            };
            let (Some(from), [to]) = (source, targets.as_slice()) else {
                let candidates = source
                    .as_ref()
                    .map_or(matches.as_slice(), std::slice::from_ref);
                let groups = unavailable_edge(&mut graph.impact, candidates, &targets);
                record_notice(
                    &mut notices,
                    "reference-placement-unavailable",
                    site,
                    groups,
                );
                continue;
            };
            let pair = (from, *to);
            if graph.test_classification_missing(pair, rule, endpoint_test || rule.test_site(file))
            {
                graph.impact.pairs.insert(pair);
                record_notice(
                    &mut notices,
                    "test-classification-unavailable",
                    site,
                    BTreeSet::from([from, *to]),
                );
                continue;
            }
            references
                .entry(package_source)
                .or_default()
                .push(Reference {
                    target_module: Some(*to),
                    target_kind: target.kind.as_deref(),
                    sites: std::slice::from_ref(site),
                    endpoint_is_test: endpoint_test,
                });
        }
    }
    project_edges(graph, rule, references, notices);
}

fn unavailable_edge(impact: &mut Impact, sources: &[usize], targets: &[usize]) -> BTreeSet<usize> {
    if targets.is_empty() {
        impact.outgoing.extend(sources);
    } else {
        for &from in sources {
            impact.pairs.extend(
                targets
                    .iter()
                    .filter(|&&to| to != from)
                    .map(|&to| (from, to)),
            );
        }
    }
    sources.iter().chain(targets).copied().collect()
}

fn project_edges<'a>(
    graph: &mut Graph<'a>,
    rule: &Rule,
    references: BTreeMap<Option<usize>, Vec<Reference<'a>>>,
    notices: SiteNotices<'a>,
) {
    for ((reason, path, groups), (line, occurrences)) in notices {
        graph.notices.push(Notice {
            reason,
            path: Some(path),
            line: (rule.group_by == GroupBy::WorkspacePackage).then_some(line),
            gap: None,
            layer: None,
            code: None,
            occurrences: Some(occurrences),
            groups: groups.into_iter().map(|id| graph.nodes[id]).collect(),
            held: reason != "no-direct-definition",
            record: None,
        });
    }
    for (package_source, references) in references {
        let projection = project(references, SiteBasis::All, &[], true, |site| {
            let source =
                package_source.or_else(|| match graph.files.get(site.file()).map(Vec::as_slice) {
                    Some([id]) => Some(*id),
                    _ => None,
                });
            (source, rule.test_site(site.file()))
        });
        graph.edges.extend(
            projection
                .edges
                .into_iter()
                .filter(|((from, to), _)| from != to),
        );
    }
}

fn target_groups(
    graph: &Graph<'_>,
    policy: &Policy,
    rule: &Rule,
    target: &EntityRow,
    index: &EntityIndex<'_>,
) -> Option<Vec<usize>> {
    let paths: Vec<_> = definition_paths(target)
        .chain(
            index
                .members
                .get(target.key.as_str())
                .into_iter()
                .flatten()
                .flat_map(|entity| definition_paths(entity)),
        )
        .chain(
            index
                .virtual_paths
                .get(target.key.as_str())
                .into_iter()
                .flatten()
                .copied(),
        )
        .collect();
    if !paths.is_empty() && paths.iter().all(|path| !policy.scope.contains(path)) {
        return None;
    }
    if rule.group_by == GroupBy::WorkspacePackage {
        return index
            .packages_by_entity
            .get(target.key.as_str())
            .map(|&id| vec![id]);
    }
    let groups: BTreeSet<_> = paths
        .iter()
        .filter_map(|path| graph.files.get(path))
        .flatten()
        .copied()
        .collect();
    if groups.is_empty() && !paths.is_empty() {
        return None;
    }
    Some(groups.into_iter().collect())
}
