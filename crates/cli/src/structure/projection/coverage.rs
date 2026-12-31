use std::collections::{BTreeMap, BTreeSet};

use gosanja_schema::snapshot::{GapKind, GapRow, Layer, LayerState, Scope};

use super::{Graph, Source, constraint, entities::EntityIndex, group_ids, layer_present};
use crate::structure::evidence::Notice;
use crate::structure::policy::{GroupBy, Policy, Rule};

pub(super) fn scope_overlaps(selector: &str, scope: &str) -> bool {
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

pub(super) fn scope_for<'a>(scopes: &[&'a Scope], path: &str) -> Option<&'a Scope> {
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
        .filter(|(file, _)| graph.file_owner(file) == Some(scope))
        .flat_map(|(_, ids)| ids.iter().copied())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub(in crate::structure) fn document_missing(gap: &GapRow) -> bool {
    matches!(
        gap.gap,
        GapKind::SourceUnavailable
            | GapKind::UndecodableDocument
            | GapKind::DocumentOutsideRoot
            | GapKind::UnknownFile
    ) || gap.gap == GapKind::SkippedFile && gap.loses_base_facts()
}

fn group_coverage<'a>(
    graph: &mut Graph<'a>,
    source: Source<'a>,
    policy: &Policy,
    rule: &Rule,
    current: bool,
) {
    let snapshot = source.snapshot;
    let mut assigned = BTreeSet::new();
    for (line, file) in &snapshot.files {
        let file = file.path.as_str();
        let Some(ids) = graph.files.get(file) else {
            continue;
        };
        assigned.extend(ids.iter().copied());
        if ids.len() != 1 && !(rule.exclude_tests && graph.tests.file(file)) {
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
        // A module can be entirely absent on this target, yet have all
        // its constrained files checked under another selection.
        if source.observed.is_some() || policy.scope.selected_builds_only {
            for (_, gap) in &snapshot.gaps {
                if (source.covered(gap) || policy.scope.selected_builds_only && constraint(gap))
                    && let Some(path) = gap.file.as_deref()
                    && policy.scope.contains(path)
                {
                    assigned.extend(group_ids(&graph.nodes, policy, rule.group_by, path));
                }
            }
        }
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
}

// A missing layer holds only the references it leaves in doubt, so the notice itself holds nothing.
fn note_missing_marks(graph: &mut Graph<'_>, rule: &Rule) {
    for scope in graph.scopes.clone() {
        for &layer in rule.test_layers() {
            if !layer_present(scope, layer) {
                let groups = scope_groups(graph, scope.identity());
                graph.notice(
                    "required-layer-unavailable",
                    Some(&scope.path),
                    &groups,
                    None,
                );
                if let Some(notice) = graph.notices.last_mut() {
                    notice.scope_id = scope.id.as_deref();
                    notice.layer = Some(layer);
                }
            }
        }
    }
}

pub(super) fn add_coverage<'a>(
    graph: &mut Graph<'a>,
    source: Source<'a>,
    policy: &Policy,
    rule: &Rule,
    current: bool,
    index: &EntityIndex<'_>,
) {
    let snapshot = source.snapshot;
    group_coverage(graph, source, policy, rule, current);
    if graph.files.is_empty() || graph.scopes.is_empty() {
        graph.impact.scope_unavailable = true;
        graph.notice(
            "no-observed-files-in-scope",
            None,
            &[],
            Some(("manifest.json", 1)),
        );
    }
    if rule.reads_test_marks() {
        note_missing_marks(graph, rule);
    }
    let syntax_required = rule.test_attribute_pattern.is_some();
    for scope in graph.scopes.clone() {
        if scope.layers.base == LayerState::Present
            && (!syntax_required || scope.layers.syntax == LayerState::Present)
        {
            continue;
        }
        let groups = scope_groups(graph, scope.identity());
        let groups = if groups.is_empty() && scope.id.is_some() && rule.group_by != GroupBy::File {
            policy
                .modules
                .iter()
                .filter(|module| {
                    module
                        .paths
                        .iter()
                        .any(|path| scope_overlaps(path, &scope.path))
                        || module.package.is_some() && module.paths.is_empty()
                })
                .filter_map(|module| graph.nodes.binary_search(&module.name.as_str()).ok())
                .collect()
        } else {
            groups
        };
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
        if let Some(notice) = graph.notices.last_mut() {
            notice.scope_id = scope.id.as_deref();
        }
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
    add_gap_coverage(graph, source, policy, rule, index);
}

#[expect(
    clippy::too_many_lines,
    reason = "coverage notices and held directions use the same scoped gap"
)]
fn add_gap_coverage<'a>(
    graph: &mut Graph<'a>,
    source: Source<'a>,
    policy: &Policy,
    rule: &Rule,
    index: &EntityIndex<'_>,
) {
    let syntax_required = rule.test_attribute_pattern.is_some();
    let mut advisories = BTreeMap::new();
    for (row, gap) in &source.snapshot.gaps {
        if source.covered(gap) {
            continue;
        }
        let file = gap
            .file
            .as_deref()
            .or_else(|| gap.anchor.as_ref().map(|anchor| anchor.file.as_str()));
        if file.is_some_and(|file| !policy.scope.contains(file))
            || gap
                .scope
                .as_ref()
                .is_some_and(|path| !graph.scopes.iter().any(|scope| scope.identity() == path))
        {
            continue;
        }
        *graph
            .gap_rows
            .entry((file, gap.scope.as_deref(), gap.gap))
            .or_default() += 1;
        let gap_in_tests = rule.exclude_tests
            && file.is_some_and(|file| {
                graph.tests.file(file)
                    || constraint(gap)
                        && gap.range.is_some_and(|range| {
                            graph.tests.entities().any(|key| {
                                index.entities[key].def.as_ref().is_some_and(|def| {
                                    def.file == file
                                        && def.body.is_some_and(|body| body.contains(range))
                                })
                            })
                        })
            });
        let syntax_loss = syntax_required && gap.may_lose_written_attributes();
        let position_loss =
            gap.gap == GapKind::PositionOutOfRange && matches!(gap.layer, None | Some(Layer::Base));
        let skipped = gap.gap == GapKind::UnknownValue
            && (matches!(gap.layer, None | Some(Layer::Base | Layer::Unknown))
                || syntax_required && gap.layer == Some(Layer::Syntax));
        let producing_scope = gap.scope.as_deref().and_then(|id| {
            graph
                .scopes
                .iter()
                .copied()
                .find(|scope| scope.identity() == id)
        });
        let groups = if let Some(file) = file {
            group_ids(&graph.nodes, policy, rule.group_by, file)
        } else {
            gap.scope
                .as_deref()
                .map_or_else(Vec::new, |scope| scope_groups(graph, scope))
        };
        let outside = gap_in_tests
            || policy.scope.selected_builds_only && constraint(gap)
            || file.is_some() && groups.is_empty();
        let prevents_judgment = !outside && (gap.loses_base_facts() || syntax_loss || skipped);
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
            scope_id: producing_scope.and_then(|scope| scope.id.as_deref()),
            path: file.or_else(|| producing_scope.map(|scope| scope.path.as_str())),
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
            GapKind::ScopeUnavailable
                | GapKind::AmbiguousScopeReference
                | GapKind::UnresolvedModule
                | GapKind::LayerDiagnostic
                | GapKind::UnattributedReferences
                | GapKind::OverlappingBodies
                | GapKind::Unanchored
                | GapKind::PositionOutOfRange
                | GapKind::SourceUnavailable
                | GapKind::SkippedFile
        ) {
            let count = advisories
                .entry((
                    gap.gap,
                    gap.layer,
                    gap.code.as_deref(),
                    note.scope_id,
                    groups,
                ))
                .or_insert(note)
                .occurrences
                .get_or_insert(0);
            *count = count.saturating_add(gap.count.unwrap_or(1));
        }
    }
    graph.notices.extend(advisories.into_values());
}
