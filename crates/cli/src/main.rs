//! The `gosanja` command line.
//!
//! Exit codes: 0 success, 1 validation failure, 2 usage or compatibility refusal, 3 adapter or
//! input failure.

use std::ffi::OsString;
use std::io::{self, Write};
use std::process::ExitCode;

mod command;
mod discover;
mod impact;
mod index;
mod input;
mod snapshot;
mod structure;

use command::{Failure, Options, tell, usage, written};

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            if !failure.message.is_empty() {
                tell(format_args!("gosanja: {}", failure.message));
            }
            if failure.usage {
                tell(format_args!("{}", command::usage_of(&args)));
            }
            ExitCode::from(failure.code)
        }
    }
}

fn write_stdout(text: &str) -> Result<(), Failure> {
    let mut stdout = io::stdout().lock();
    written(
        stdout
            .write_all(text.as_bytes())
            .and_then(|()| stdout.flush()),
    )
}

fn help_flag(arg: &std::ffi::OsStr) -> bool {
    arg == "--help" || arg == "-h"
}

fn run(args: &[OsString]) -> Result<(), Failure> {
    let (command, rest) = args
        .split_first()
        .ok_or_else(|| usage("no command given"))?;
    let show_usage = match (command.to_str(), rest) {
        (Some("--help" | "-h" | "help"), []) => true,
        (
            Some(
                "index" | "pack" | "unpack" | "validate" | "diff" | "impact" | "llms" | "adapter"
                | "structure",
            ),
            [flag],
        ) => help_flag(flag),
        (Some("adapter"), [sub, flag]) => (sub == "list" || sub == "describe") && help_flag(flag),
        (Some("structure"), [sub, flag]) => {
            (sub == "draft" || sub == "check" || sub == "review" || sub == "explain")
                && help_flag(flag)
        }
        _ => false,
    };
    if show_usage {
        return write_stdout(&format!("{}\n", command::USAGE));
    }
    match command.to_str() {
        Some("--version" | "-V" | "version") if rest.is_empty() => {
            write_stdout(concat!("gosanja ", env!("CARGO_PKG_VERSION"), "\n"))
        }
        Some("index") => index::index(&Options::parse_with_repeated(
            rest,
            &[
                "--scip",
                "--adapter",
                "--root",
                "--out",
                "--layers",
                "--cache",
                "--target",
                "--features",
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
        Some("impact") => impact::impact(&Options::parse_with_switches(
            rest,
            &["--depth"],
            &["--all"],
        )?),
        Some("structure") => structure::run(rest),
        Some("llms") if rest.is_empty() => write_stdout(include_str!("../../../llms.txt")),
        Some("llms") => Err(usage("llms takes no arguments")),
        _ => Err(usage(&format!(
            "unknown command {}",
            command.to_string_lossy()
        ))),
    }
}
