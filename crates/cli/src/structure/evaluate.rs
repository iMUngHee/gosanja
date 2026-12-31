use std::collections::BTreeSet;

use gosanja_schema::snapshot::Manifest;

use crate::command::{Failure, INPUT_FAILED, fail};

use super::evidence::Notice;
use super::policy::{self, GroupBy, Kind, Policy};
use super::projection;
use super::report::{self, Check, Coverage, Inputs, ModuleView, Report, RuleReport};

#[expect(
    clippy::too_many_lines,
    reason = "check and explain assemble one report from the same rule results"
)]
pub(super) fn evaluate<'a>(
    policy: &'a Policy,
    current: projection::Source<'a>,
    previous: Option<projection::Source<'a>>,
    subject: Option<&'a str>,
    inputs: Inputs<'a>,
    policy_id: Option<&'a str>,
) -> Result<Report<'a>, Failure> {
    let composite = current
        .snapshot
        .manifest
        .as_ref()
        .is_some_and(Manifest::is_composite)
        || previous
            .and_then(|source| source.snapshot.manifest.as_ref())
            .is_some_and(Manifest::is_composite);
    let tool_matches = inputs.previous.as_ref().is_some_and(|previous| {
        previous.tool == inputs.current.tool
            && (composite || previous.schema == inputs.current.schema)
    });
    let snapshot_paths: BTreeSet<_> = current
        .snapshot
        .files
        .iter()
        .map(|(_, file)| file.path.as_str())
        .collect();
    let named_module =
        subject.is_some_and(|subject| policy.modules.iter().any(|module| module.name == subject));
    if let Some(subject) = subject
        && !named_module
        && !snapshot_paths.contains(subject)
        && !current
            .snapshot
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
        .filter(|module| match subject {
            Some(subject) if named_module => module.name == subject,
            Some(subject) => module.contains(subject),
            None => true,
        })
        .collect();
    modules.sort_unstable_by_key(|module| module.name.as_str());
    let mut rules = Vec::new();
    let mut status = report::Status::default();
    let mut refuses_cycles = false;
    for rule in &policy.rules {
        let graph = projection::build(current, policy, rule, true, policy_id.is_some());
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
        let result = evaluate_rule(
            policy,
            rule,
            graph,
            previous,
            tool_matches,
            chosen.as_ref(),
            policy_id.map(|_| &snapshot_paths),
        );
        status = status.max(result.status);
        refuses_cycles |= rule.kind == Kind::NoCycles;
        rules.push(result);
    }
    if let Some(subject) = subject.filter(|_| rules.is_empty()) {
        return Err(fail(
            INPUT_FAILED,
            format!("no rule places module or file {subject:?}"),
        ));
    }
    rules.sort_unstable_by_key(|rule| rule.name);
    let check = policy_id.map(|policy_id| Check {
        policy_id,
        modules: std::mem::take(&mut modules),
    });
    Ok(Report {
        format_version: if refuses_cycles {
            4
        } else if composite {
            3
        } else if check.is_some() {
            2
        } else {
            1
        },
        schema: if refuses_cycles {
            Some("0.4")
        } else {
            composite.then_some("0.3")
        },
        status,
        inputs,
        module: subject,
        modules: modules
            .into_iter()
            .map(|module| ModuleView {
                name: &module.name,
                paths: &module.paths,
                description: module.description.as_deref(),
                files: snapshot_paths
                    .iter()
                    .copied()
                    .filter(|file| policy.scope.contains(file) && module.contains(file))
                    .collect(),
            })
            .collect(),
        check,
        rules,
    })
}

fn evaluate_rule<'a>(
    policy: &'a Policy,
    rule: &'a policy::Rule,
    mut graph: projection::Graph<'a>,
    previous: Option<projection::Source<'a>>,
    tool_matches: bool,
    chosen: Option<&BTreeSet<&str>>,
    snapshot_paths: Option<&BTreeSet<&'a str>>,
) -> RuleReport<'a> {
    let previous_graph = if rule.kind == Kind::NoCycleRegression {
        previous.map(|snapshot| projection::build(snapshot, policy, rule, false, false))
    } else {
        None
    };
    let mut allowed = report::directions::allowed(rule);
    let mut comparison = None;
    let (status, held, mut violations) = match rule.kind {
        Kind::AllowedDependencies => report::directions::directions(&graph, rule, chosen, &allowed),
        Kind::NoCycleRegression => {
            let (status, compared, violations) =
                report::comparison::compare(&graph, previous_graph.as_ref(), rule, tool_matches);
            comparison = Some(compared);
            (status, report::Held::default(), violations)
        }
        Kind::NoCycles => report::cyclic::refuse(&graph, rule, chosen),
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
        if rule.kind != Kind::AllowedDependencies {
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
    let check = snapshot_paths
        .map(|paths| report::check::RuleCheck::new(rule, &mut graph, &allowed, paths));
    let workspace = graph
        .workspace
        .take()
        .filter(|_| rule.kind == Kind::AllowedDependencies);
    let workspace = workspace.map(|workspace| {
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
    let notes = std::mem::take(&mut graph.notices)
        .into_iter()
        .filter(|note| relevant(note) || held.has_end_in(note))
        .collect();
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
            notes,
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
        check,
    }
}
