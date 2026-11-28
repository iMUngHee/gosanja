//! Process entry point for the Rust adapter.

use gosanja_adapter_rust::{Indexer, run};
use std::process::ExitCode;

fn main() -> ExitCode {
    run(std::env::args_os().skip(1), Indexer::Embedded)
}
