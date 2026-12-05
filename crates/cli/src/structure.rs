use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::time::Instant;

use gosanja_core::graph::is_valid_path;
use serde::Serialize;

use crate::command::{Failure, INPUT_FAILED, Options, REFUSED, fail, usage};

mod evaluate;
mod evidence;
mod input;
mod policy;
mod projection;
mod report;

use evaluate::evaluate;
use input::{Checked, checked};
use policy::Policy;
use report::{ConfigReport, Input, Inputs};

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
                    .ok_or_else(|| {
                        usage("--config-only expects a repository-relative UTF-8 file path without a trailing slash")
                    })?;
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
            input.snapshot_id = self.snapshot_id.as_deref();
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
