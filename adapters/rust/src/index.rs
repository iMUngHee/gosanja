//! The base layer's index, made with rust-analyzer's libraries.

mod files;
pub mod load;
pub mod scip;

/// What makes the base layer's index.
#[derive(Debug, Clone, Copy)]
pub enum Indexer {
    /// The adapter itself, in a child that loads the project with the rust-analyzer libraries
    /// the adapter is built with.
    Embedded,
    /// The program named `rust-analyzer` on `PATH`, run as its `scip` command is.
    Program,
}
