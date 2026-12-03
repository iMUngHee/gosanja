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

use policy::{Kind, Policy};
use report::{Coverage, Inputs, Report, RuleReport};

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
    if let Some(subject) = subject
        && !policy.modules.iter().any(|module| module.name == subject)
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
    let subjects: BTreeSet<_> = subject.map_or_else(BTreeSet::new, |subject| {
        policy
            .modules
            .iter()
            .filter(|module| {
                module.name == subject
                    || module
                        .paths
                        .iter()
                        .any(|prefix| policy::matches_path(prefix, subject))
            })
            .map(|module| module.name.as_str())
            .collect()
    });
    let description = (subjects.len() == 1)
        .then(|| {
            policy
                .modules
                .iter()
                .find(|module| subjects.contains(module.name.as_str()))
                .and_then(|module| module.description.as_deref())
        })
        .flatten();
    let mut rules = Vec::new();
    for rule in &policy.rules {
        let graph = projection::build(current, policy, rule, true);
        let chosen = subject.map(|subject| {
            graph
                .nodes
                .iter()
                .copied()
                .filter(|node| *node == subject || subjects.contains(node))
                .collect::<BTreeSet<_>>()
        });
        if chosen.as_ref().is_some_and(BTreeSet::is_empty) {
            continue;
        }
        let mut result = evaluate_rule(policy, rule, graph, previous, tool_matches);
        if let Some(chosen) = chosen {
            result.narrow(&chosen);
        }
        rules.push(result);
    }
    if rules.is_empty() {
        return Err(fail(
            INPUT_FAILED,
            format!(
                "no rule places module or file {:?}",
                subject.unwrap_or_default()
            ),
        ));
    }
    rules.sort_unstable_by_key(|rule| rule.name);
    let status = rules
        .iter()
        .map(|rule| rule.status)
        .max()
        .unwrap_or_default();
    Ok(Report {
        format_version: 1,
        status,
        inputs: Inputs {
            current: manifest.into(),
            previous: previous_manifest.map(Into::into),
        },
        module: subject,
        description,
        rules,
    })
}

fn evaluate_rule<'a>(
    policy: &'a Policy,
    rule: &'a policy::Rule,
    graph: projection::Graph<'a>,
    previous: Option<&'a ReadSnapshot>,
    tool_matches: bool,
) -> RuleReport<'a> {
    let mut previous_graph = if rule.kind == Kind::NoCycleRegression {
        previous.map(|snapshot| projection::build(snapshot, policy, rule, false))
    } else {
        None
    };
    let (status, held, comparison, violations) = match rule.kind {
        Kind::AllowedDependencies => {
            let (status, held, violations) = report::directions(&graph, rule);
            (status, held, None, violations)
        }
        Kind::NoCycleRegression => {
            let (status, comparison, violations) =
                report::compare(&graph, previous_graph.as_ref(), rule, tool_matches);
            (status, Vec::new(), Some(comparison), violations)
        }
    };
    RuleReport {
        name: &rule.name,
        status,
        coverage: Coverage {
            include: &policy.scope.include,
            exclude: &policy.scope.exclude,
            files: graph.files.len(),
            groups: graph.nodes.len(),
            excluded_files: graph.excluded_files,
            observed_pairs: graph.edges.len(),
            held_pairs: held,
            gap_rows: graph.gap_rows,
            notes: graph.notices,
            previous: previous_graph
                .as_mut()
                .map_or_else(Vec::new, |graph| std::mem::take(&mut graph.notices)),
        },
        allowed: report::allowed(rule),
        violations,
        comparison,
    }
}
