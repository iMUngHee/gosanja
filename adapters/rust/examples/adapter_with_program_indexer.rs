//! The adapter with the indexer that is a program on `PATH`. The adapter's tests run this one
//! where they put an indexer of their own there, to hand the adapter an index that is
//! malformed, fabricated or absent. It is not installed.

use gosanja_adapter_rust::{Indexer, run};
use std::process::ExitCode;

fn main() -> ExitCode {
    run(std::env::args_os().skip(1), Indexer::Program)
}
