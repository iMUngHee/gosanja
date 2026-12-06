//! The `gosanja` command line.
//!
//! Exit codes: 0 success, 1 validation failure, 2 usage or compatibility refusal, 3 adapter or
//! input failure.

use std::ffi::OsString;
use std::io::{self, Write};
use std::process::ExitCode;

mod command;
mod discover;
mod index;
mod snapshot;
mod structure;

use command::{Failure, INPUT_FAILED, Options, fail, usage};

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure { code, message }) => {
            if !message.is_empty() {
                eprintln!("gosanja: {message}");
            }
            ExitCode::from(code)
        }
    }
}

fn run(args: &[OsString]) -> Result<(), Failure> {
    let (command, rest) = args
        .split_first()
        .ok_or_else(|| usage("no command given"))?;
    match command.to_str() {
        Some("index") => index::index(&Options::parse_with_repeated(
            rest,
            &[
                "--scip",
                "--adapter",
                "--root",
                "--out",
                "--layers",
                "--cache",
            ],
            &[
                "--bundle",
                "--without-sources",
                "--without-structure-report",
            ],
            &["--scope"],
        )?),
        Some("adapter") => discover::command::run(rest),
        Some("pack") => snapshot::pack(&Options::parse_with_switches(
            rest,
            &["--out", "--config"],
            &[
                "--comparison",
                "--without-sources",
                "--without-structure-report",
            ],
        )?),
        Some("unpack") => snapshot::unpack(&Options::parse(rest, &["--out"])?),
        Some("validate") => snapshot::validate(&Options::parse(rest, &["--root"])?),
        Some("diff") => snapshot::diff(&Options::parse_with_switches(
            rest,
            &["--out"],
            &["--bundle"],
        )?),
        Some("structure") => structure::run(rest),
        Some("llms") if rest.is_empty() => {
            let mut stdout = io::stdout().lock();
            stdout
                .write_all(include_str!("../../../llms.txt").as_bytes())
                .and_then(|()| stdout.flush())
                .map_err(|error| fail(INPUT_FAILED, error.to_string()))
        }
        Some("llms") => Err(usage("llms takes no arguments")),
        _ => Err(usage(&format!(
            "unknown command {}",
            command.to_string_lossy()
        ))),
    }
}
