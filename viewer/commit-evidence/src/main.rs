#![forbid(unsafe_code)]

mod command;
mod evidence;
mod git;
mod input;
mod patch;
mod reference_sites;

use command::{OutputMode, Result};
use std::process::ExitCode;

fn main() -> ExitCode {
    command::execute(std::env::args_os().skip(1), reference_sites::BYTES)
}
