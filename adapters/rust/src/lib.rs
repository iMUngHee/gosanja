//! `gosanja-adapter-rust`: the base layer from rust-analyzer's libraries and the syntax layer
//! from syn, behind the adapter contract (`spec/adapter-contract.md`).

mod adapter;
mod base;
pub mod build;
pub mod calls;
pub mod index;
pub mod ownership;
mod path;
mod project;
mod result;
pub mod syntax;
pub mod target;

pub use adapter::run;
pub use index::Indexer;
