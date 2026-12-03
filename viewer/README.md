# Gosanja viewer model

`gosanja-viewer-model` loads a snapshot and provides read-only queries in native Rust
and WebAssembly. It consumes only bytes supplied by the caller. Snapshot discovery,
source acquisition and running the indexing engine belong to the caller.

Start a `SnapshotBuilder` with `manifest.json` and limits, then call `read_table` with
each file in `Table::ALL` order. A table may be empty. The caller can release its
bytes after the call. `finish` checks references and returns an immutable model.

The loader requires the current snapshot version while the schema is at major zero.
It checks JSONL framing, table counts, discriminants, row identities, path and range
shapes, scope and target ownership where used, closed references and acyclic
containment. It ignores unknown fields. Full producer validation, including row
serialization order and claims about symbol derivation, belongs to `gosanja validate`.
The viewer's native tests compare shared malformed cases with that validator.

Query pages have explicit coverage. A recorded empty page reports an absence of
matching snapshot rows. Unavailable layers and gaps limit what can be concluded.
A completeness-affecting gap of unknown scope applies conservatively to every
plausible scope. Hiding tests removes recorded test rows and preserves navigation
ancestors and unmarked rows. Coverage reports missing test evidence where applicable.
Offset pages default to 50 rows and accept limits from 1 through 200.

Attach source with `SnapshotModel::source`. Its size and SHA-256 must match the file
row before the viewer decodes it. Source coordinates preserve CRLF and expose UTF-8
byte columns, UTF-16 code-unit columns, Unicode scalar columns and absolute byte
offsets. A range that cannot be mapped retains its recorded coordinates and an
explicit failure status. Use `call_observations` for call evidence that establishes
only a line or a point. File listings retain paths outside the recorded scopes,
and `scope_of_file` identifies these paths for grouping.

## Verification

The root gate runs `viewer/check.sh`. It also runs on its own from any directory.
Install the WASM target for the toolchain pinned by the repository and make Node
and `cargo-deny` available.

The viewer checks its production dependencies for both targets. The repository's
root policy also covers the core validator used by viewer tests.

```sh
rustup target add wasm32-unknown-unknown
viewer/check.sh
```

For a native measurement, supply a directory holding a validated snapshot to the
release example. To measure peak RSS on Linux, run the built binary as a fresh
process under `/usr/bin/time -f '%M KiB'`.

```sh
cargo build --manifest-path viewer/Cargo.toml --locked --release --example memory_probe
viewer/target/release/examples/memory_probe /path/to/snapshot
```
