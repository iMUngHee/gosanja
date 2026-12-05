use std::collections::BTreeSet;

use gosanja_core::validate::ReadSnapshot;

use crate::command::{Failure, INPUT_FAILED, fail};

use super::evidence::Notice;
use super::policy::{self, GroupBy, Kind, Policy};
use super::projection;
use super::report::{self, Coverage, Inputs, ModuleView, Report, RuleReport};

pub(super) fn evaluate<'a>(
    policy: &'a Policy,
    current: &'a ReadSnapshot,
    previous: Option<&'a ReadSnapshot>,
    subject: Option<&'a str>,
    inputs: Inputs<'a>,
) -> Result<Report<'a>, Failure> {
    let manifest = current
        .manifest
        .as_ref()
        .expect("checked snapshot has a manifest");
    let previous_manifest = previous.and_then(|item| item.manifest.as_ref());
    let tool_matches = previous_manifest.is_some_and(|previous| {
        previous.tool == manifest.tool && previous.schema == manifest.schema
    });
    let named_module =
        subject.is_some_and(|subject| policy.modules.iter().any(|module| module.name == subject));
    if let Some(subject) = subject
        && !named_module
        && !current.files.iter().any(|(_, file)| file.path == subject)
        && !current
            .gaps
            .iter()
            .any(|(_, gap)| gap.file.as_deref() == Some(subject))
    {
        return Err(fail(
            INPUT_FAILED,
            format!("unknown module or file {subject:?}"),
        ));
    }
    let mut modules: Vec<_> = policy
        .modules
        .iter()
        .filter(|module| {
            subject.is_some_and(|subject| {
                if named_module {
                    module.name == subject
                } else {
                    module.contains(subject)
                }
            })
        })
        .collect();
    modules.sort_unstable_by_key(|module| module.name.as_str());
    let mut rules = Vec::new();
    let mut status = report::Status::default();
    for rule in &policy.rules {
        let graph = projection::build(current, policy, rule, true);
        let chosen: Option<BTreeSet<_>> = subject.map(|subject| {
            if rule.group_by == GroupBy::File {
                graph
                    .nodes
                    .iter()
                    .copied()
                    .filter(|node| {
                        *node == subject
                            || named_module && modules.iter().any(|module| module.contains(node))
                    })
                    .collect()
            } else {
                modules.iter().map(|module| module.name.as_str()).collect()
            }
        });
        if chosen.as_ref().is_some_and(BTreeSet::is_empty) {
            continue;
        }
        let result = evaluate_rule(policy, rule, graph, previous, tool_matches, chosen.as_ref());
        status = status.max(result.status);
        rules.push(result);
    }
    if let Some(subject) = subject.filter(|_| rules.is_empty()) {
        return Err(fail(
            INPUT_FAILED,
            format!("no rule places module or file {subject:?}"),
        ));
    }
    rules.sort_unstable_by_key(|rule| rule.name);
    Ok(Report {
        format_version: 1,
        status,
        inputs,
        module: subject,
        modules: modules
            .into_iter()
            .map(|module| ModuleView {
                name: &module.name,
                paths: &module.paths,
                description: module.description.as_deref(),
                files: current
                    .files
                    .iter()
                    .map(|(_, file)| file.path.as_str())
                    .filter(|file| policy.scope.contains(file) && module.contains(file))
                    .collect(),
            })
            .collect(),
        rules,
    })
}

fn evaluate_rule<'a>(
    policy: &'a Policy,
    rule: &'a policy::Rule,
    mut graph: projection::Graph<'a>,
    previous: Option<&'a ReadSnapshot>,
    tool_matches: bool,
    chosen: Option<&BTreeSet<&str>>,
) -> RuleReport<'a> {
    let previous_graph = if rule.kind == Kind::NoCycleRegression {
        previous.map(|snapshot| projection::build(snapshot, policy, rule, false))
    } else {
        None
    };
    let mut allowed = report::directions::allowed(rule);
    let (status, held, comparison, mut violations) = match rule.kind {
        Kind::AllowedDependencies => {
            let (status, held, violations) =
                report::directions::directions(&graph, rule, chosen, &allowed);
            (status, held, None, violations)
        }
        Kind::NoCycleRegression => {
            let (status, comparison, violations) =
                report::comparison::compare(&graph, previous_graph.as_ref(), rule, tool_matches);
            (
                status,
                report::Held::default(),
                Some(comparison),
                violations,
            )
        }
    };
    let files = chosen.map(|names| {
        graph
            .files
            .iter()
            .filter(|(_, ids)| ids.iter().any(|&id| names.contains(graph.nodes[id])))
            .map(|(&file, _)| file)
            .collect::<BTreeSet<_>>()
    });
    if let Some(names) = chosen {
        allowed.retain(|direction| direction.includes(names));
        if comparison.is_some() {
            violations.retain(|violation| violation.includes(names));
        }
    }
    let observed_pairs = graph
        .edges
        .keys()
        .filter(|&&(from, to)| {
            chosen.is_none_or(|names| {
                names.contains(graph.nodes[from]) || names.contains(graph.nodes[to])
            })
        })
        .count();
    let gap_rows = graph.gap_counts(chosen.zip(files.as_ref()), policy, rule.group_by);
    let guidance = chosen.map(|names| report::directions::incoming(&graph, rule, names));
    let workspace = graph.workspace.take().map(|workspace| {
        workspace.report(
            &graph,
            rule,
            chosen,
            held.count != 0 || status == report::Status::Indeterminate,
        )
    });
    let relevant = |note: &Notice<'_>| {
        chosen.is_none_or(|names| {
            note.groups.iter().any(|group| names.contains(group))
                || note
                    .path
                    .is_some_and(|path| files.as_ref().is_some_and(|files| files.contains(path)))
                || note.groups.is_empty()
                    && (note.path.is_none() || note.reason == "required-layer-unavailable")
        })
    };
    RuleReport {
        name: &rule.name,
        status,
        coverage: Coverage {
            include: &policy.scope.include,
            exclude: &policy.scope.exclude,
            files: files.as_ref().map_or(graph.files.len(), BTreeSet::len),
            groups: chosen.map_or(graph.nodes.len(), BTreeSet::len),
            excluded_files: chosen.is_none().then_some(graph.excluded_files),
            observed_pairs,
            held,
            gap_rows,
            notes: graph.notices.into_iter().filter(&relevant).collect(),
            previous: previous_graph
                .into_iter()
                .flat_map(|graph| graph.notices)
                .filter(relevant)
                .collect(),
        },
        allowed,
        violations,
        comparison,
        workspace,
        guidance,
    }
}
