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

## Diff queries

Load both snapshots with the snapshot builder. Start a diff::DiffBuilder from the diff 0.8 manifest
and supply entities, externals, relations and candidates in DiffTable::ALL order. The tables can be
empty. Call finish with both snapshot handles and a DiffOptions reference. Finish checks single-scope
metadata, counts and the keys recorded on each side and returns an owned DiffModel. The two source
models can then be released. Diff 0.8 has no snapshot or Git revision fingerprint. The host establishes
that the three supplied bundles belong together.

The model retains all diff rows. By default queries include tests, small internal changes and every
rename candidate. An explicit TestView::HideTests removes rows whose existing sides all carry affirmative
test evidence and returns the full, matching and excluded counts with each page. Recorded test
containers also classify nested definitions through containment. Opt-in path conventions are tagged
separately. Candidate evidence records the engine's ranks and scores, next
recorded margin and competing rows. Candidates stay distinct from actual rekeys.

Use impact for the four review groups, raw_rows for the unprojected input, and modules, edges and
treemap_entities for graphs and drill-down. Reference counts use each recorded reference row once and
take its first site. Entity placement and reference targets use the same definition, declaration,
group and parent rules. Coverage counts references without an assignment and visible entity rows
without a module on either side. File groups default to recorded parent directories. Hosts can supply path grouping and
dependency rules for their own workspace. Module IDs and layer order are built from the union and
remain stable when tests are toggled. Treemap weights omit the parent rectangle for any entity with
children; the parent row and entities without body evidence stay accessible.

Both sides carry recorded visibility spelling. The visibility transition fact is present only when
the diff producer records a changed visibility property. The public surface includes additions,
removals and recorded visibility changes classified as public by the caller's heuristic profile.
Other entity rows remain in the internal review group. Rows with no public or non-public classification
are marked unclassified and counted separately. Lines- or outline-only changes carry their own tag.
Entity names and parent names are separate, leaving display conventions to the host. A nearby gap
(within two lines) describes proximity. File and layer failures have separate evidence, and the header retains the
diff manifest's comparison omissions. The score, visibility, test and coverage facts describe the
recorded index; the Git host owns any commit attribution. For Git or source navigation, entity anchors
carry the side's entity key, canonical path, recorded name and body ranges, file size and SHA-256.
The model never opens files or invokes Git.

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
