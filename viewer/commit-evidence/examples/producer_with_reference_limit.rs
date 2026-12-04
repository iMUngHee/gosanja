//! Runs the producer with a small reference section budget for integration tests.

#![forbid(unsafe_code)]

#[path = "../src/command.rs"]
mod command;
#[path = "../src/evidence.rs"]
mod evidence;
#[path = "../src/git.rs"]
mod git;
#[path = "../src/input.rs"]
mod input;
#[path = "../src/patch.rs"]
mod patch;
#[path = "../src/reference_sites.rs"]
mod reference_sites;

use command::{OutputMode, Result};
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let limit = args
        .next()
        .and_then(|value| value.to_str()?.parse::<usize>().ok())
        .expect("supply a reference section limit before the producer's arguments");
    command::execute(args, limit.min(reference_sites::BYTES))
}
