# Release self-index history

For each workspace release, build Gosanja and the Rust adapter from the newer release.
Index both source revisions with those binaries, the same compiler and indexer, and
`--layers base,syntax`. Validate both snapshots and compare them with the newer
release's `gosanja diff`. Record the source revisions, measurement tool versions,
counts, and any gaps that affect the comparison before creating the new release tag.
Use the previous release tag as the old source ref. When reconstructing an untagged
checkpoint, record its commit and how it was selected.

Use separate source and output directories. Build the binaries from the newer
source with `cargo build --locked -p gosanja -p gosanja-adapter-rust`. With `gosanja`
and `adapter` set to their absolute paths, archive each source ref into a directory
named `source` beneath its own scratch directory:

```sh
mkdir -p "$scratch/source"
git archive "$source_ref" | tar -x -C "$scratch/source"
"$gosanja" index --adapter "$adapter" --root "$scratch/source" \
  --out "$scratch/snapshot" --layers base,syntax
"$gosanja" validate "$scratch/snapshot" --root "$scratch/source"
# After repeating the above for both source refs:
"$gosanja" diff "$old_snapshot" "$new_snapshot" --out "$diff_output"
```

Read the index and diff manifests for counts and layer coverage. Use the module,
package, and unreferenced-definition checks described in the
[self-check conventions](CONVENTIONS.md#the-engines-map-of-its-own-code).
The numbers describe observed structure and evidence coverage. Read changes in
counts alongside the gap kinds and the scope of the two inputs.

## diff (0.1.0 -> 0.2.0, tool-version: 0.2.0)

Measured on 2026-11-27 on Linux x86-64. Both sources were untagged. The old
checkpoint is `f3294e4a0fa6e5ac1825642d80b80872b452d577`, the last commit on
`main` with workspace version 0.1.0. The new checkpoint is
`fb521ab281dd9d6300b019cae837ddd1766ec7de`, the current 0.2.0 commit at the time
of measurement and the source of both measurement binaries.

Cargo and rustc were 1.99.1, and rust-analyzer was `0.3.3049-standalone`.
Both snapshots validated with schema 0.6 and had the base and syntax layers
present. The comparison covers the Rust workspace. The diff manifest lists
`calls` and `test` under `not_compared`.

| Measure | 0.1.0 | 0.2.0 |
| --- | ---: | ---: |
| Indexed files | 26 | 77 |
| Entities | 946 | 3,036 |
| Relations | 10,615 | 42,672 |
| Source module pairs | 57 | 126 |
| Package layering violations | 0 | 0 |
| Unreferenced definition candidates | 3 | 6 |
| Gaps | 813 | 7,195 |
| Open calls | 61 | 361 |

The diff added 2,114 entities, removed 24, changed 90, and rekeyed one. It added
33,195 relations and removed 1,138. The largest new gap kind was
`overlapping-bodies` with 3,933 rows. The larger source tree includes the Rust
adapter, which was absent in the 0.1.0 checkpoint.

## diff (0.2.0 -> 0.3.0, tool-version: 0.3.0)

Measured on 2026-11-29 on Linux x86-64. The old source is the tag `v0.2.0`,
`fb521ab281dd9d6300b019cae837ddd1766ec7de`. The new source is
`2f7d93d6de1efdd6b83a981a0041c702e84f03b7`, the commit that prepares 0.3.0 and the
source of both measurement binaries; the release commit adds this record to it and
nothing else.

Cargo and rustc were 1.99.1, and the indexer was the adapter's own analyser,
`rust-analyzer 0.0.358+gosanja.2`. Both snapshots validated with schema 0.7 and had
the base and syntax layers present. Each source was indexed twice, and the two runs
of each agreed in every relation and gap row. The comparison covers the Rust
workspace. The diff manifest lists `calls` and `test` under `not_compared`.

| Measure | 0.2.0 | 0.3.0 |
| --- | ---: | ---: |
| Indexed files | 77 | 97 |
| Entities | 3,036 | 3,819 |
| Relations | 42,682 | 54,846 |
| Source module pairs | 126 | 145 |
| Package layering violations | 0 | 0 |
| Unreferenced definition candidates | 4 | 4 |
| Gaps | 3,267 | 4,155 |
| Open calls | 361 | 429 |

The diff added 849 entities, removed 66, changed 93, and rekeyed two. It added
14,220 relations and removed 2,056. The largest gap kind on both sides is
`opaque-region`, 2,874 rows and 3,691; `overlapping-bodies` has 5 on each.

The 0.2.0 column differs from the one the entry above gives for the same source,
because the tool is another. Relations are 42,682 where 0.2.0's own tool gave
42,672, and unreferenced definition candidates 4 where they were 6: names written
inside format strings are references, as `USAGE` is in the command line's
`format!("{problem}\n{USAGE}")`. Gaps are 3,267 where they were 7,195: bodies that
share one extent are reported once for each set of keys and no longer once for
each pair, which took `overlapping-bodies` from 3,933 rows to 5.

## diff (0.3.0 -> 0.4.0, tool-version: 0.4.0)

Measured on 2026-12-03 on Linux x86-64. The old source is the tag `v0.3.0`,
`d360cfebada36b1368d5f0510dcb63157a7ff44f`. The new source is
`345108321b3b1b81ced424716dde63512c14a6ea`, the commit that prepares 0.4.0 and the
source of both measurement binaries. The release commit adds this record.

Cargo and rustc were 1.99.1. All runs used the Rust adapter's embedded
`rust-analyzer 0.0.358+gosanja.2`, with base and syntax present. Both snapshots
validated with schema 0.9. Each source was indexed twice and its two runs agreed in
every relation and gap row. The comparison covers the Rust workspace. The diff
manifest lists `calls` and `test` under `not_compared`.

| Measure | 0.3.0 | 0.4.0 |
| --- | ---: | ---: |
| Indexed files | 97 | 97 |
| Entities | 3,819 | 3,898 |
| Relations | 54,846 | 56,375 |
| Source module pairs | 145 | 148 |
| Package layering violations | 0 | 0 |
| Unreferenced definition candidates | 4 | 4 |
| Gaps | 4,155 | 4,336 |
| Open calls | 429 | 454 |

The diff added 143 entities, removed 64, changed 84, and rekeyed zero. It added
2,610 relations and removed 1,081. The largest gap kind was `opaque-region`, which
grew from 3,691 to 3,847 rows. Its largest per-file increase was 36 rows in
`crates/core/tests/sidecar_cases.rs`.
