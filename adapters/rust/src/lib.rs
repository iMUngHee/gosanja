//! `gosanja-adapter-rust`: the base layer from `rust-analyzer scip` and the syntax layer from
//! syn, behind adapter contract 0.4 (`spec/adapter-contract.md`).

mod adapter;
mod base;
pub mod build;
pub mod calls;
pub mod index;
pub mod ownership;
mod project;
mod result;
pub mod syntax;

pub use adapter::run;
pub use base::Indexer;
