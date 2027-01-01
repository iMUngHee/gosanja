# Cycles for the Gosanja viewer

Read [the feature files](../../spec/features/) to see what a user can rely on. Each expectation names a Rust integration test. The repository tool checks the files and can run the named tests without the browser. It runs separately from the gosanja executable and has its own Cargo lockfile.

From the repository root, with the Rust toolchain installed, run

```sh
cargo run --locked --manifest-path tools/cycles/Cargo.toml -- check
cargo run --locked --manifest-path tools/cycles/Cargo.toml -- relate F-MAP-001
cargo run --locked --manifest-path tools/cycles/Cargo.toml -- hash F-MAP-001
cargo run --locked --manifest-path tools/cycles/Cargo.toml -- test --format json
```

- `check` validates all contracts, IDs, runner names, related links, pending changes, case ownership and exception references. Only `test` confirms that the named tests actually run.
- `relate F-ID` shows one step of outgoing and incoming review references. Following a link means reading the other specification. The direction carries no execution or dependency claim.
- `hash [F-ID...]` prints the current c1 digests. Add `--pending` for targets and retirements.
- `test [F-ID...]` checks the current contracts, including ones awaiting replacement or retirement. Select runners with repeated `--runner NAME`, isolate cases with `--each`, or set an exception date with `--date YYYY-MM-DD` (UTC today by default). A missing or ignored test gives no verdict. Output from Cargo goes to stderr.

All four commands accept `--format json`. Exit 0 indicates success, 1 indicates a failed check or case, and 2 indicates an invalid invocation or a missing verdict. Run tests only in a trusted checkout. Cargo builds and executes the checkout's Rust code.

## Files

This is a repository-specific TOML and Cargo implementation of the [Cycles draft](https://github.com/iMUngHee/cycles/blob/05d11147d073d75a8be63b416acf0abe2d466f8d/docs/schema.md). The draft's YAML files and shell runner settings cannot be used directly. The c1 digest covers the same fields. Its English and Korean published vectors run in [tests/cli.rs](tests/cli.rs).

- [cycles.toml](../../cycles.toml) uses version 1. A runner selects a Cargo package and an integration test target in `viewer/Cargo.toml`. Case names are exact libtest names. The tool checks each named result even when several cases run together.
- `spec/features/**/*.toml` holds one or more `[[features]]` tables per file and `[[features.expectations]]` for each case. Scope names refer to modules in [viewer/gosanja.toml](../../viewer/gosanja.toml). These assignments are declarations. They do not follow from a test's location. The initial contracts refer to [RFC 1](../../spec/rfcs/001-viewer.md).
- `spec/pending.toml` may contain `[[features]]` targets and a top-level `retire` array of IDs. Write `pending = true` on the current entry for either change. A new ID has only its ID and the marker in its feature file. Remove the marker on promotion. Targets include a case and runner name even before that runner is configured.
- `spec/exceptions.toml` may contain `[[exceptions]]` tables with `feature`, `cases`, `issue`, `why` and a quoted ISO date `until`. An exception is valid through that day and its case must fail. A passing exception fails the check. A missing or ignored test cannot be excepted.
- Optional `[paths]` keys `features`, `pending` and `exceptions` override the defaults. The top-level `exception_max_days` limits the time until expiry.

The checks use one checkout. Changes to the meaning of a feature, the adequacy of a test, and approval of a new target remain review decisions.
