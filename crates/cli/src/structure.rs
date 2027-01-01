use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::time::Instant;

use gosanja_core::{bundle, graph::is_valid_path};
use serde::Serialize;

use crate::command::{Failure, INPUT_FAILED, Options, REFUSED, fail, usage, written};
use crate::input::{Checked, checked, checked_with_policy};

mod attachment;
mod builds;
mod cycles;
mod diagram;
mod draft;
mod evaluate;
mod evidence;
mod policy;
mod projection;
mod report;

pub(super) use attachment::AttachmentPolicy;
use evaluate::evaluate;
use policy::Policy;
use report::{ConfigReport, Input, Inputs};

enum Request<'a> {
    Snapshot(&'a Path, Option<&'a str>),
    ConfigOnly(&'a str),
}

impl<'a> Request<'a> {
    fn parse(command: &OsStr, options: &'a Options) -> Result<Self, Failure> {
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
                    .ok_or_else(|| {
                        usage("--config-only expects a repository-relative UTF-8 file path without a trailing slash")
                    })?;
                Request::ConfigOnly(subject)
            }
            _ => {
                return Err(usage(
                    "expected check SNAPSHOT, review SNAPSHOT, explain SNAPSHOT SUBJECT, or explain --config-only PATH",
                ));
            }
        };
        if options.get("--also").is_some() {
            if !matches!(request, Self::Snapshot(_, None)) {
                return Err(usage("--also is only available for structure check"));
            }
        } else if options.all("--previous").nth(1).is_some() {
            return Err(usage("--previous given twice"));
        }
        Ok(request)
    }
}

fn load_policy(config: &Path) -> Result<(Policy, String), Failure> {
    let bytes = fs::read_to_string(config)
        .map_err(|error| fail(INPUT_FAILED, format!("{}: {error}", config.display())))?;
    parse_policy(config, bytes)
}

fn parse_policy(config: &Path, bytes: String) -> Result<(Policy, String), Failure> {
    let policy = Policy::parse(&bytes)
        .map_err(|error| fail(REFUSED, format!("{}: {error}", config.display())))?;
    Ok((policy, bytes))
}

/// Group the files as in the first module rule. A file with multiple owners
/// has no single module to speak for it.
#[derive(Default)]
pub(super) struct Modules {
    pub rule: Option<String>,
    pub owners: std::collections::BTreeMap<String, String>,
    pub descriptions: std::collections::BTreeMap<String, String>,
}

pub(super) fn modules(
    path: &Path,
    input: &Checked,
    bytes: Option<String>,
) -> Result<Modules, Failure> {
    let Some(bytes) = bytes else {
        return Ok(Modules::default());
    };
    let (policy, _) = parse_policy(path, bytes)?;
    let Some(rule) = policy
        .rules
        .iter()
        .find(|rule| rule.group_by != policy::GroupBy::File)
    else {
        return Ok(Modules::default());
    };
    let graph = projection::build((&input.snapshot).into(), &policy, rule, true, true);
    let mut groups = Modules {
        rule: Some(rule.name.clone()),
        ..Modules::default()
    };
    let mut membership = graph.files;
    if let Some(packages) = graph.package_files {
        membership.clear();
        for (id, files) in packages.into_iter().enumerate() {
            for file in files {
                membership.entry(file).or_default().push(id);
            }
        }
    }
    for (file, ids) in membership {
        if let [id] = ids.as_slice() {
            groups
                .owners
                .insert(file.to_owned(), graph.nodes[*id].to_owned());
        }
    }
    for module in policy.modules {
        if let Some(description) = module.description {
            groups.descriptions.insert(module.name, description);
        }
    }
    Ok(groups)
}

struct Candidate {
    current: Checked,
    policy: Policy,
    policy_id: String,
    policy_us: u128,
}

impl Candidate {
    fn read(path: &Path, options: &Options) -> Result<Self, Failure> {
        let (current, (policy, bytes), policy_us) = if options.has("--snapshot-config") {
            if options.get("--config").is_some() {
                return Err(usage(
                    "--snapshot-config and --config are mutually exclusive",
                ));
            }
            let (current, (start, bytes)) = checked_with_policy(path)?;
            let policy = parse_policy(path, bytes)?;
            (current, policy, start.elapsed().as_micros())
        } else {
            let start = Instant::now();
            let policy = match options.get("--config") {
                Some(config) => load_policy(config)?,
                None => load_policy(Path::new("gosanja.toml")).map_err(|mut error| {
                    if error.code == INPUT_FAILED {
                        error.message.push_str(
                            "\nUse --config FILE or, if the snapshot includes a policy, --snapshot-config.",
                        );
                    }
                    error
                })?,
            };
            let elapsed = start.elapsed().as_micros();
            (checked(path)?, policy, elapsed)
        };
        Ok(Self {
            current,
            policy,
            policy_id: bundle::policy_id(bytes.as_bytes()),
            policy_us,
        })
    }
}

fn review(args: &[OsString]) -> Result<(), Failure> {
    let options = Options::parse_with_repeated(
        args,
        &["--config", "--previous", "--previous-config"],
        &["--snapshot-config", "--previous-snapshot-config", "--brief"],
        &["--require-file"],
    )?;
    let [path] = options.positional.as_slice() else {
        return Err(usage("expected structure review SNAPSHOT"));
    };
    let required = options
        .all("--require-file")
        .map(|file| {
            file.to_str()
                .filter(|s| is_valid_path(s) && !s.contains(char::is_control))
                .ok_or_else(|| {
                    usage("--require-file expects a repository-relative UTF-8 file path without control characters")
                })
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let use_attached = options.has("--previous-snapshot-config");
    if use_attached && options.get("--previous-config").is_some() {
        return Err(usage(
            "--previous-snapshot-config and --previous-config are mutually exclusive",
        ));
    }
    let previous = options.get("--previous");
    if use_attached && previous.is_none() {
        return Err(usage(
            "--previous-snapshot-config requires --previous SNAPSHOT",
        ));
    }
    let Candidate {
        current,
        policy,
        policy_id,
        ..
    } = Candidate::read(path, &options)?;
    let (previous, prior) = match previous {
        Some(path) if use_attached => {
            let (previous, (_, bytes)) = checked_with_policy(path)?;
            (Some(previous), Some(parse_policy(path, bytes)?))
        }
        _ => {
            let prior = options
                .get("--previous-config")
                .map(load_policy)
                .transpose()?;
            (previous.map(checked).transpose()?, prior)
        }
    };
    builds::compare(&current, previous.as_ref(), false)?;
    let report = evaluate(
        &policy,
        (&current.snapshot).into(),
        previous.as_ref().map(|item| (&item.snapshot).into()),
        None,
        Inputs {
            current: current.input(),
            previous: previous.as_ref().map(Checked::input),
        },
        Some(&policy_id),
    )?;
    let review = report::review::assess(
        &report,
        &policy,
        &current.snapshot,
        previous.as_ref().map(|item| &item.snapshot),
        prior.as_ref().map(|(policy, _)| policy),
        required,
    );
    let previous_id = prior
        .as_ref()
        .map(|(_, bytes)| bundle::policy_id(bytes.as_bytes()));
    let mut out = io::stdout().lock();
    let brief = options.has("--brief");
    written(
        report::text::write_review(&review, previous_id.as_deref(), brief, &mut out)
            .and_then(|()| {
                if brief {
                    report::text::write_brief(&report, &mut out)
                } else {
                    report::text::write_text(&report, &mut out)
                }
            })
            .and_then(|()| out.flush()),
    )?;
    if review.status.code() != 0 {
        return Err(fail(review.status.code(), ""));
    }
    Ok(())
}

fn json_output(options: &Options) -> Result<bool, Failure> {
    let json = match options.get("--format").map(Path::as_os_str) {
        None => false,
        Some(value) if value == "text" => false,
        Some(value) if value == "json" => true,
        _ => return Err(usage("--format must be text or json")),
    };
    if options.get("--also").is_some() && (json || options.has("--timings")) {
        return Err(usage("--also supports text output without --timings"));
    }
    Ok(json)
}

pub(super) fn run(args: &[OsString]) -> Result<(), Failure> {
    let Some((command, args)) = args.split_first() else {
        return Err(usage(
            "expected draft, diagram, cycles, check, review or explain",
        ));
    };
    match command.to_str() {
        Some("draft") => draft::run(args),
        Some("diagram") => diagram::run(args),
        Some("cycles") => cycles::run(args),
        Some("review") => review(args),
        _ => check_or_explain(command, args),
    }
}

fn check_or_explain(command: &OsStr, args: &[OsString]) -> Result<(), Failure> {
    let start = Instant::now();
    let options = Options::parse_with_repeated(
        args,
        &["--config", "--format", "--config-only"],
        &["--timings", "--snapshot-config"],
        &["--previous", "--also"],
    )?;
    let request = Request::parse(command, &options)?;
    let json = json_output(&options)?;
    match request {
        Request::Snapshot(path, None) if options.get("--also").is_some() => {
            builds::run(path, &options)
        }
        Request::ConfigOnly(subject) => {
            if options.has("--snapshot-config") {
                return Err(usage("--snapshot-config requires a snapshot"));
            }
            let phase = Instant::now();
            let (policy, _) = load_policy(
                options
                    .get("--config")
                    .unwrap_or_else(|| Path::new("gosanja.toml")),
            )?;
            let policy_us = phase.elapsed().as_micros();
            let phase = Instant::now();
            if policy.modules.iter().any(|module| module.name == subject) {
                return Err(usage(
                    "--config-only expects a file path; use snapshot explain for a declared module",
                ));
            }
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
            let Candidate {
                current,
                policy,
                policy_id,
                policy_us,
            } = Candidate::read(path, &options)?;
            let previous = options.get("--previous").map(checked).transpose()?;
            builds::compare(&current, previous.as_ref(), timed)?;
            let phase = Instant::now();
            let inputs = Inputs {
                current: current.input(),
                previous: previous.as_ref().map(Checked::input),
            };
            let policy_id = subject.is_none().then_some(policy_id.as_str());
            let report = evaluate(
                &policy,
                (&current.snapshot).into(),
                previous.as_ref().map(|item| (&item.snapshot).into()),
                subject,
                inputs,
                policy_id,
            )?;
            let evaluate_us = phase.elapsed().as_micros();
            let phase = Instant::now();
            write_report(json, &report, |out| report::text::write_text(&report, out))?;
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
    let result = if json {
        serde_json::to_writer(&mut out, report)
            .map_err(io::Error::from)
            .and_then(|()| writeln!(out))
    } else {
        text(&mut out)
    };
    written(result.and_then(|()| out.flush()))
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

impl Checked {
    fn manifest(&self) -> &gosanja_schema::snapshot::Manifest {
        self.snapshot
            .manifest
            .as_ref()
            .expect("checked snapshot has a manifest")
    }

    fn input(&self) -> Input<'_> {
        Input::identified(self.manifest(), &self.snapshot_id)
    }

    fn timing(&self) -> SnapshotTiming<'_> {
        SnapshotTiming {
            input: self.input(),
            read_us: self.read_us,
            validate_us: self.validate_us,
            hash_us: self.hash_us,
        }
    }
}
