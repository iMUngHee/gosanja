---
paths:
  - "crates/**"
  - "adapters/rust/**"
  - "viewer/**/*.rs"
  - "viewer/**/Cargo.toml"
---
# Rust

## Placement and names

- Put shared contract types in `crates/schema/`. [unchecked: review which public contract owns the type]
- Put snapshot joins and publication in `crates/core/`. [unchecked: trace the snapshot state and publisher]
- Put process options and exit codes in `crates/cli/src/main.rs` or the command it calls. [unchecked: trace the public process entry point]
- Keep CLI structure projection separate from rendering, with the renderer consuming the report it receives. See `crates/cli/src/structure/`. [unchecked: inspect the renderer imports and output]
- Assign each production core and CLI source file to one group in `crates/core/gosanja.toml` or `crates/cli/gosanja.toml` with its repository-relative path. [unchecked: run scripts/self-check.sh and inspect the core and CLI policy reports]
- Keep compiler-specific facts inside `adapters/rust/src/`, with syntax, calls, build and emission in their respective modules. [unchecked: inspect the adapter module and its call direction]
- Keep private adapter children behind their parent interface when splitting a module. See `adapters/rust/src/build/mod.rs`. [unchecked: review visibility and direct or re-exported references in the adapter inventory]
- Follow the owner's existing module layout, such as `build/units.rs` with `build/units/tests.rs` or `build/mod.rs` with named children. [unchecked: compare the neighbouring module and its tests]
- Use snake_case for functions and modules, as in `write_snapshot`. [unchecked: check nearby functions and modules]
- Use PascalCase for types, as in `BuildContext`. [unchecked: check names against the contract]
- Keep helpers private unless another module calls them, and use `pub(crate)` for crate-only interfaces that need wider visibility. [unchecked: inspect all callers and re-exports]
- Reserve public library exports for real external callers, such as the snapshot types in `crates/schema/src/snapshot.rs`. [unchecked: review the public API and its uses]

## Failures and documentation

- Keep expected failures typed until the caller translates them at a process or protocol boundary. See `crates/core/src/adapter.rs` and `crates/cli/src/main.rs`. [unchecked: follow the type across the failure path]
- Let the CLI choose the process exit code and prefix user-facing failures on stderr. See `main` in `crates/cli/src/main.rs`. [unchecked: compare exit status and both streams through the CLI]
- Keep machine-readable output on stdout when the command defines it. [unchecked: compare report bytes and stdout/stderr independently]
- Panic on a broken invariant with the expected condition in the message. [unchecked: examine negative paths and whether callers can recover]
- Document a public type or function's invariants and meaningful error or panic conditions in its doc comment. [unchecked: review the contract alongside its entry point]
- Comment why a source read, allocation or lifetime matters where its caller and frequency justify the decision. [unchecked: evaluate the actual work and ownership]

## Tests and dependencies

- Keep a private unit test beside its owner and use `#[cfg(test)] mod tests;` for a larger private suite. See `adapters/rust/src/build/units.rs`. [unchecked: review the test's visibility and the behaviour it observes]
- Keep CLI and adapter process cases under their crate's `tests/` and name each test for the outcome it proves. [unchecked: compare target names, case lists and ignore state before a move]
- Use a `#[path]` child in an existing integration target when needed to organise a suite without changing its Cargo target. See `adapters/rust/tests/end_to_end.rs`. [unchecked: compare the before and after test inventories]
- Cover each new snapshot fact with the owning fixture and golden. [unchecked: inspect the fact and its nearest negative case]
- Use Rust Edition 2024 and the compiler pinned in `rust-toolchain.toml`. [unchecked: keep workspace manifests aligned with the pin]
- Read a dependency's locked API before using it and review its feature and licence changes in the workspace's `deny.toml`. [unchecked: inspect cargo tree, the lock and the approved licence rationale]
- Keep the workspace's audited dependency and licence policy passing. [check: rust-audit]
- Declare only root package directions allowed by `gosanja.toml`, including the adapter's dev-only edge to core. [check: cargo-declarations]
- Write first-party engine and adapter code without unsafe code. [check: rust-clippy]
- Apply the workspace unsafe prohibition to native viewer targets. [check: viewer-clippy]
- Use `#[expect(lint, reason = "...")]` when a parsed first-party lint override is necessary. [check: rust-authored-attributes]
- Inspect lint attributes written inside macro token streams during review. [unchecked: the authored parser visits parsed attributes outside macro token bodies]
