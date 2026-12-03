use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

use gosanja_core::validate::{self, ReadSnapshot};
use gosanja_core::write::SnapshotFiles;

use crate::{Failure, INPUT_FAILED, Options, REFUSED, fail, usage};

mod policy;
mod projection;
mod report;
mod workspace;

use policy::{GroupBy, Kind, Policy};
use report::{Coverage, Inputs, ModuleView, Report, RuleReport};

pub(super) fn run(args: &[OsString]) -> Result<(), Failure> {
    let Some((command, args)) = args.split_first() else {
        return Err(usage("expected structure check or structure explain"));
    };
    let options = Options::parse(args, &["--config", "--previous", "--format"])?;
    let (current, subject) = match (command.to_str(), options.positional.as_slice()) {
        (Some("check"), [current]) => (current, None),
        (Some("explain"), [current, subject]) => (
            current,
            Some(
                subject
                    .to_str()
                    .ok_or_else(|| usage("module or file must be UTF-8"))?,
            ),
        ),
        _ => {
            return Err(usage(
                "structure check takes one snapshot; structure explain also takes a module or file",
            ));
        }
    };
    let json = match options.get("--format").map(Path::as_os_str) {
        None => false,
        Some(value) if value == "text" => false,
        Some(value) if value == "json" => true,
        _ => return Err(usage("--format must be text or json")),
    };
    let config = options
        .get("--config")
        .unwrap_or_else(|| Path::new("gosanja.toml"));
    let policy = fs::read_to_string(config)
        .map_err(|error| fail(INPUT_FAILED, format!("{}: {error}", config.display())))?;
    let policy = Policy::parse(&policy)
        .map_err(|error| fail(REFUSED, format!("{}: {error}", config.display())))?;
    let current = checked(current)?;
    let previous = options.get("--previous").map(checked).transpose()?;
    let report = evaluate(&policy, &current, previous.as_ref(), subject)?;
    let mut stdout = io::stdout().lock();
    if json {
        serde_json::to_writer(&mut stdout, &report)
            .map_err(|error| fail(INPUT_FAILED, error.to_string()))?;
        writeln!(stdout).map_err(|error| fail(INPUT_FAILED, error.to_string()))?;
    } else {
        report::write_text(&report, stdout)
            .map_err(|error| fail(INPUT_FAILED, error.to_string()))?;
    }
    let code = report.status.code();
    if subject.is_none() && code != 0 {
        Err(fail(code, ""))
    } else {
        Ok(())
    }
}

fn checked(path: &Path) -> Result<ReadSnapshot, Failure> {
    let mut files = SnapshotFiles::read_manifest(path);
    let refuse = |error| fail(REFUSED, format!("{}: {error}", path.display()));
    validate::check_version(&files).map_err(refuse)?;
    files.read_tables(path);
    let snapshot = validate::read_checked(&files, None).map_err(refuse)?;
    if snapshot.diagnostics.is_empty() {
        return Ok(snapshot);
    }
    let diagnostics = snapshot
        .diagnostics
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    Err(fail(
        INPUT_FAILED,
        format!("{}: {diagnostics}", path.display()),
    ))
}

fn evaluate<'a>(
    policy: &'a Policy,
    current: &'a ReadSnapshot,
    previous: Option<&'a ReadSnapshot>,
    subject: Option<&'a str>,
) -> Result<Report<'a>, Failure> {
    let manifest = current
        .manifest
        .as_ref()
        .expect("checked snapshot has a manifest");
    let previous_manifest = previous.and_then(|previous| previous.manifest.as_ref());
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
        inputs: Inputs {
            current: manifest.into(),
            previous: previous_manifest.map(Into::into),
        },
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
    let mut allowed = report::allowed(rule);
    let (status, held, comparison, mut violations) = match rule.kind {
        Kind::AllowedDependencies => {
            let (status, held, violations) = report::directions(&graph, rule, chosen, &allowed);
            (status, held, None, violations)
        }
        Kind::NoCycleRegression => {
            let (status, comparison, violations) =
                report::compare(&graph, previous_graph.as_ref(), rule, tool_matches);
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
    let workspace = graph.workspace.take().map(|workspace| {
        workspace.report(
            &graph,
            rule,
            chosen,
            held.count != 0 || status == report::Status::Indeterminate,
        )
    });
    let relevant = |note: &projection::Notice<'_>| {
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
    }
}
