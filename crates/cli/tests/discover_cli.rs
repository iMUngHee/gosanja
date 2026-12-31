//! Installed adapters: how the engine finds them, lists them and chooses one by marker file.
//!
//! Every `gosanja` here runs as a process whose environment is cleared and then built by the
//! test: the binary, hard-linked into a directory of its own, a `PATH` of links to the utilities the
//! fake adapter needs, and a home, a cache and an adapter search path inside the test's
//! temporary directory. Fake adapters are scripts the test writes, each running
//! `fixtures/fake-adapter/adapter.sh` with options; every `gosanja` process gets its own
//! directory of invocation records.
#![cfg(unix)]

#[path = "discover_cli/account.rs"]
mod account;
#[path = "discover_cli/adapter_command.rs"]
mod adapter_command;
#[path = "discover_cli/build_selection.rs"]
mod build_selection;
#[path = "discover_cli/index_options.rs"]
mod index_options;
#[path = "discover_cli/search.rs"]
mod search;
#[path = "discover_cli/selection.rs"]
mod selection;
#[path = "discover_cli/support.rs"]
mod support;
