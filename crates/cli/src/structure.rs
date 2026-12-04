use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::time::{Instant, UNIX_EPOCH};

use gosanja_core::graph::is_valid_path;
use gosanja_core::validate::{self, ReadSnapshot};
use gosanja_core::write::SnapshotFiles;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{Failure, INPUT_FAILED, Options, REFUSED, fail, usage};

mod policy;
mod projection;
mod report;
mod workspace;

use policy::{GroupBy, Kind, Policy};
use report::{
    ConfigReport, Coverage, Input, Inputs, ModuleView, Report, RuleReport, SnapshotIdentity,
};

enum Request<'a> {
    Snapshot(&'a Path, Option<&'a str>),
    ConfigOnly(&'a str),
}

impl<'a> Request<'a> {
    fn parse(command: &std::ffi::OsStr, options: &'a Options) -> Result<Self, Failure> {
        let request = match (
            command.to_str(),
            options.positional.as_slice(),
            options.get("--config-only"),
        ) {
            (Some("check"), [current], None) => Request::Snapshot(current, None),
            (Some("explain"), [current, subject], None) => Request::Snapshot(
                current,
                Some(
                    subject
                        .to_str()
                        .ok_or_else(|| usage("module or file must be UTF-8"))?,
                ),
            ),
            (Some("explain"), [], Some(path)) if options.get("--previous").is_none() => {
                let subject = path
                    .to_str()
                    .filter(|path| is_valid_path(path))
                    .ok_or_else(|| usage("--config-only needs a repository-relative UTF-8 path"))?;
                Request::ConfigOnly(subject)
            }
            _ => {
                return Err(usage(
                    "expected check SNAPSHOT, explain SNAPSHOT SUBJECT, or explain --config-only PATH",
                ));
            }
        };
        Ok(request)
    }
}

pub(super) fn run(args: &[OsString]) -> Result<(), Failure> {
    let start = Instant::now();
    let Some((command, args)) = args.split_first() else {
        return Err(usage("expected structure check or structure explain"));
    };
    let options = Options::parse_with_switches(
        args,
        &["--config", "--previous", "--format", "--config-only"],
        &["--timings"],
    )?;
    let request = Request::parse(command, &options)?;
    let json = match options.get("--format").map(Path::as_os_str) {
        None => false,
        Some(value) if value == "text" => false,
        Some(value) if value == "json" => true,
        _ => return Err(usage("--format must be text or json")),
    };
    let config = options
        .get("--config")
        .unwrap_or_else(|| Path::new("gosanja.toml"));
    let phase = Instant::now();
    let policy = fs::read_to_string(config)
        .map_err(|error| fail(INPUT_FAILED, format!("{}: {error}", config.display())))?;
    let policy = Policy::parse(&policy)
        .map_err(|error| fail(REFUSED, format!("{}: {error}", config.display())))?;
    let policy_us = phase.elapsed().as_micros();
    match request {
        Request::ConfigOnly(subject) => {
            let phase = Instant::now();
            let report = ConfigReport::new(&policy, subject);
            let evaluate_us = phase.elapsed().as_micros();
            let phase = Instant::now();
            write_report(json, &report, |out| report.write_text(out))?;
            if options.has("--timings") {
                write_timings(&Timings {
                    format_version: 1,
                    policy_us,
                    current: None,
                    previous: None,
                    evaluate_us,
                    write_report_us: phase.elapsed().as_micros(),
                    total_us: start.elapsed().as_micros(),
                })?;
            }
            Ok(())
        }
        Request::Snapshot(path, subject) => {
            let timed = options.has("--timings");
            let include_identity = subject.is_some() || timed;
            let current = checked(path, include_identity)?;
            let previous = options
                .get("--previous")
                .map(|path| checked(path, include_identity))
                .transpose()?;
            let phase = Instant::now();
            let inputs = Inputs {
                current: current.input(subject.is_some()),
                previous: previous.as_ref().map(|item| item.input(subject.is_some())),
            };
            let report = evaluate(
                &policy,
                &current.snapshot,
                previous.as_ref().map(|item| &item.snapshot),
                subject,
                inputs,
            )?;
            let evaluate_us = phase.elapsed().as_micros();
            let phase = Instant::now();
            write_report(json, &report, |out| report::write_text(&report, out))?;
            if timed {
                write_timings(&Timings {
                    format_version: 1,
                    policy_us,
                    current: Some(current.timing()),
                    previous: previous.as_ref().map(Checked::timing),
                    evaluate_us,
                    write_report_us: phase.elapsed().as_micros(),
                    total_us: start.elapsed().as_micros(),
                })?;
            }
            if subject.is_none() && report.status.code() != 0 {
                return Err(fail(report.status.code(), ""));
            }
            Ok(())
        }
    }
}

fn write_report(
    json: bool,
    report: &impl Serialize,
    text: impl FnOnce(&mut io::StdoutLock<'_>) -> io::Result<()>,
) -> Result<(), Failure> {
    let mut out = io::stdout().lock();
    let failed = |error: io::Error| fail(INPUT_FAILED, error.to_string());
    if json {
        serde_json::to_writer(&mut out, report)
            .map_err(|error| fail(INPUT_FAILED, error.to_string()))?;
        writeln!(out).map_err(failed)?;
    } else {
        text(&mut out).map_err(failed)?;
    }
    out.flush().map_err(failed)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
struct Timings<'a> {
    format_version: u32,
    policy_us: u128,
    #[serde(skip_serializing_if = "Option::is_none")]
    current: Option<SnapshotTiming<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    previous: Option<SnapshotTiming<'a>>,
    evaluate_us: u128,
    write_report_us: u128,
    total_us: u128,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
struct SnapshotTiming<'a> {
    input: Input<'a>,
    read_us: u128,
    validate_us: u128,
    hash_us: u128,
}

fn write_timings(timings: &Timings<'_>) -> Result<(), Failure> {
    let line =
        serde_json::to_string(timings).map_err(|error| fail(INPUT_FAILED, error.to_string()))?;
    writeln!(io::stderr().lock(), "{line}").map_err(|error| fail(INPUT_FAILED, error.to_string()))
}

struct Checked {
    snapshot: ReadSnapshot,
    identity: Option<SnapshotIdentity>,
    read_us: u128,
    validate_us: u128,
    hash_us: u128,
}

impl Checked {
    fn manifest(&self) -> &gosanja_schema::snapshot::Manifest {
        self.snapshot
            .manifest
            .as_ref()
            .expect("checked snapshot has a manifest")
    }

    fn input(&self, identified: bool) -> Input<'_> {
        let mut input = Input::from(self.manifest());
        if identified {
            input.identity = self.identity.as_ref();
        }
        input
    }

    fn timing(&self) -> SnapshotTiming<'_> {
        SnapshotTiming {
            input: self.input(true),
            read_us: self.read_us,
            validate_us: self.validate_us,
            hash_us: self.hash_us,
        }
    }
}

fn checked(path: &Path, include_identity: bool) -> Result<Checked, Failure> {
    let mut phase = Instant::now();
    let mut files = SnapshotFiles::read_manifest(path);
    let manifest_read = phase.elapsed();
    let refuse = |error| fail(REFUSED, format!("{}: {error}", path.display()));
    phase = Instant::now();
    validate::check_version(&files).map_err(refuse)?;
    let version_check = phase.elapsed();
    phase = Instant::now();
    files.read_tables(path);
    let table_read = phase.elapsed();
    phase = Instant::now();
    let snapshot = validate::read_checked(&files, None).map_err(refuse)?;
    let snapshot_check = phase.elapsed();
    if snapshot.diagnostics.is_empty() {
        let phase = Instant::now();
        let fingerprint = include_identity.then(|| snapshot_id(&files));
        let hash_us = phase.elapsed().as_micros();
        let identity = fingerprint.map(|snapshot_id| SnapshotIdentity {
            snapshot_id,
            manifest_created_unix_ms: fs::metadata(path.join("manifest.json"))
                .and_then(|metadata| metadata.created())
                .ok()
                .and_then(|created| created.duration_since(UNIX_EPOCH).ok())
                .map(|duration| duration.as_millis()),
        });
        return Ok(Checked {
            snapshot,
            identity,
            read_us: (manifest_read + table_read).as_micros(),
            validate_us: (version_check + snapshot_check).as_micros(),
            hash_us,
        });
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

fn snapshot_id(files: &SnapshotFiles) -> String {
    let mut digest = Sha256::new();
    for (name, bytes) in files.named() {
        digest.update(name.as_bytes());
        digest.update([0, u8::from(bytes.is_some())]);
        if let Some(bytes) = bytes {
            digest.update((bytes.len() as u64).to_be_bytes());
            digest.update(bytes);
        }
    }
    let mut snapshot_id = String::from("sha256:");
    for byte in digest.finalize() {
        write!(snapshot_id, "{byte:02x}").expect("writing to a String cannot fail");
    }
    snapshot_id
}

fn evaluate<'a>(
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
    let guidance = chosen.map(|names| report::incoming(&graph, rule, names));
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
        guidance,
    }
}
