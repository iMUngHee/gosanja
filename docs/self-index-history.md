# Release self-index history

For each workspace release, measure the Rust workspace and each released adapter's
source tree. Use the previous release tag and the new release's source commit.
Build Gosanja and use adapters from the new source for every measurement of the
pair. Use the same toolchain and request `base,syntax` on both sides. Validate
the snapshots and record the diff before creating the new release tag.

When an adapter first appears, record a validated introduction baseline. Start
comparing that adapter once both release sources contain its project. For an
untagged checkpoint, record its commit and how it was selected.

## Reproducing a measurement

Set `old_source_ref` to the previous tag and `new_source_ref` to the release
source commit. Run these commands from a repository checkout with Git, tar, jq
and the pinned Rust toolchain:

```sh
scratch=$(mktemp -d)
old_source=$scratch/old-source
new_source=$scratch/new-source
mkdir -p "$old_source" "$new_source" "$scratch/bin"
git archive "$old_source_ref" | tar -x -C "$old_source"
git archive "$new_source_ref" | tar -x -C "$new_source"
(cd "$new_source" && cargo build --locked --target-dir "$scratch/target" \
  -p gosanja -p gosanja-adapter-rust)
gosanja=$scratch/target/debug/gosanja
rust_adapter=$scratch/target/debug/gosanja-adapter-rust
```

Measure the Rust workspace from each archive's root. For Go, measure
`adapters/go` as one module using the same Go version for the build and both
measurements. Releases with an embedded indexer verify its pin and build the
adapter from the new source:

```sh
(cd "$new_source/adapters/go" && GOWORK=off GOTOOLCHAIN=local \
  go build -mod=readonly -o "$scratch/bin/gosanja-adapter-go" ./cmd/gosanja-adapter-go)
(cd "$new_source" && scripts/scip-go-pin.sh check)
go_adapter=$scratch/bin/gosanja-adapter-go
```

For a release with an external indexer, use the `scip-go` source version
recorded in its measurement and put the resulting binary on `PATH`.

For TypeScript, measure `adapters/typescript` as one package. Use Node and npm
versions that satisfy the new release's adapter requirements. Install each
input's own lock and use a separate copy of the new adapter, with its exact
compiler and indexer pin, as the common tool:

```sh
ts_tool=$scratch/typescript-tool
cp -R "$new_source/adapters/typescript" "$ts_tool"
(cd "$ts_tool" && npm ci --ignore-scripts && node indexer/pin.ts apply)
for source in "$old_source" "$new_source"; do
    if [ -d "$source/adapters/typescript" ]; then
        npm --prefix "$source/adapters/typescript" ci --ignore-scripts
    fi
done
ts_adapter=$ts_tool/bin/gosanja-adapter-typescript
```

Use an explicit adapter path for every snapshot. Compare scopes that are
present in both releases. Require base and syntax coverage before comparing,
and record the diff's `not_compared` layers.

```sh
measure() {
    "$gosanja" index --without-sources --without-structure-report --adapter "$1" --root "$2" --out "$3" \
        --cache "$scratch/cache" --layers base,syntax &&
        "$gosanja" validate "$3" --root "$2" &&
        jq -e '.scopes | length > 0 and all(.[];
            .layers.base == "present" and .layers.syntax == "present")' \
            "$3/manifest.json" >/dev/null
}
compare() {
    measure "$2" "$3" "$scratch/$1.old" &&
        measure "$2" "$4" "$scratch/$1.new" &&
        "$gosanja" diff "$scratch/$1.old" "$scratch/$1.new" --out "$scratch/$1.diff"
}

compare rust "$rust_adapter" "$old_source" "$new_source"
compare go "$go_adapter" "$old_source/adapters/go" "$new_source/adapters/go"
compare typescript "$ts_adapter" "$old_source/adapters/typescript" "$new_source/adapters/typescript"
```

For an introduction baseline, run `measure` on the one available source.
Repeat each measurement into a fresh output directory and compare its
`relations.jsonl` and `gaps.jsonl` with the first run. Record any differences.

Read the snapshot and diff manifests for counts, scope and tools. Read
`files.jsonl` for counts by source directory, and check whether dependency
trees or other files outside the adapter sources were indexed. Report such
files separately so their size does not obscure changes to the adapter.
Read `gaps.jsonl` for coverage changes by kind and file. Use the module,
package, and unreferenced-definition checks in the
[self-check conventions](CONVENTIONS.md#the-engines-map-of-its-own-code).
The package-layering row applies to the Rust workspace, which defines the
rules between its workspace packages.
Record the measurement platform and tool versions alongside the results.
The numbers describe observed structure and evidence coverage. Read changes in
counts alongside the gap kinds and the scope of the two inputs.

### Carrying one comparison as a ZIP

When the measurement needs portable originals, build a comparison-capable
engine and matching adapters. Index each chosen old and new source with
the same tools and layers, leaving source capture and root policy capture
enabled. Validate both snapshot directories against their respective roots.
Export the pair with `gosanja diff OLD NEW --bundle --out comparison.gj`,
then run `gosanja validate comparison.gj`. Record the archive size, member
count, and the overlap in original digests between the two snapshots.
To audit the copy, unpack and compare both restored snapshots and their
diff to the original measured directories.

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

### Go adapter (0.2.0 to 0.3.0)

Reproduced on 2026-12-04 on Linux x86-64. The sources were `v0.2.0`
(`fb521ab281dd9d6300b019cae837ddd1766ec7de`) and `v0.3.0`
(`d360cfebada36b1368d5f0510dcb63157a7ff44f`). Gosanja 0.3.0 and Go adapter
0.2.0 (contract 0.6) were built from the latter tag. This reproduces the
historical external indexer setup. The `scip-go` binary was built from the Go
module `github.com/scip-code/scip-go@v0.2.10`, commit
`aedacd940b9c42a4885b5ff4c068598dddbb9c1d`, and used for both sources.
Cargo and rustc were 1.99.1, and Go reported `go1.27.3-X:nodwarf5`.

Both snapshots cover the `adapters/go` module and validated with schema 0.7.
Base and syntax were present, and the schema 0.6 diff lists `calls` under
`not_compared`. Two runs per source agreed in every relation and gap row.
The 0.2.0 source is the first released Go adapter tree.

| Measure | 0.2.0 | 0.3.0 |
| --- | ---: | ---: |
| Indexed files | 36 | 36 |
| Entities | 533 | 534 |
| Relations | 6,392 | 6,433 |
| Source module pairs | 19 | 19 |
| Unreferenced definition candidates | 0 | 0 |
| Gaps | 145 | 145 |
| Open calls | 98 | 98 |

The diff added one entity, changed two and added 41 relations. Removals and
rekeys were zero. `open-call` was the largest gap kind at 98 on both sides.
The maximum per-file gap increase was zero.

| Directory in `files.jsonl` | Indexed files per source |
| --- | ---: |
| Module root | 1 |
| `cmd/gosanja-adapter-go` | 11 |
| `internal/base` | 5 |
| `internal/build` | 2 |
| `internal/contract` | 1 |
| `internal/env` | 2 |
| `internal/paths` | 2 |
| `internal/scipindex` | 2 |
| `internal/syntax` | 10 |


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

### Go adapter (0.3.0 to 0.4.0)

Measured on 2026-12-04 on Linux x86-64. The sources were `v0.3.0`
(`d360cfebada36b1368d5f0510dcb63157a7ff44f`) and the 0.4.0 preparation commit
`345108321b3b1b81ced424716dde63512c14a6ea`, matching the Rust comparison.
Gosanja 0.4.0 and Go adapter 0.2.0 (contract 0.8) were built from the latter
commit. Cargo and rustc were 1.99.1, and Go reported `go1.27.3-X:nodwarf5`.
All runs used the adapter's embedded `scip-go 0.2.10+gosanja.1`.

Both `adapters/go` snapshots validated with schema 0.9 and had base and syntax
present. The schema 0.8 diff lists `calls` under `not_compared`. Two runs per
source agreed in every relation and gap row. The `files.jsonl` directory counts
match the preceding Go table in both sources. In 0.4.0, the embedded indexer's
nested module at `indexer/scip-go` contributed zero indexed files.

| Measure | 0.3.0 | 0.4.0 |
| --- | ---: | ---: |
| Indexed files | 36 | 36 |
| Entities | 534 | 548 |
| Relations | 6,433 | 6,711 |
| Source module pairs | 19 | 19 |
| Unreferenced definition candidates | 0 | 0 |
| Gaps | 145 | 149 |
| Open calls | 98 | 101 |

The diff added 16 entities, removed two, changed 18 and rekeyed zero. It added
371 relations and removed 93. `open-call` was the largest gap kind and had the
largest per-file increase, three in `internal/base/base.go`.
`overlapping-bodies` grew by one in `cmd/gosanja-adapter-go/helpers_test.go`.

### TypeScript adapter introduction (0.4.0)

Measured on 2026-12-04 on Linux x86-64. The first released TypeScript adapter
is in 0.4.0. The baseline source and tool source were the 0.4.0 preparation
commit `345108321b3b1b81ced424716dde63512c14a6ea`. The measurement used
Gosanja 0.4.0, TypeScript adapter 0.1.0 (contract 0.8), Node 26.14.0,
npm 11.21.3, TypeScript 6.0.3 and `scip-typescript 0.6.2+gosanja.9`.
The older tag `v0.3.0` predates the TypeScript package.

The `adapters/typescript` snapshot validated with schema 0.9 and had base and
syntax present. Both runs agreed in every relation and gap row. This
introduction baseline supplies the first observed counts for later release
comparisons. All 141 gaps were `open-call`. The largest concentration was
17 rows in `src/main.ts`.

| Measure | 0.4.0 |
| --- | ---: |
| Indexed files | 38 |
| Entities | 1,754 |
| Relations | 5,486 |
| Source module pairs | 35 |
| Unreferenced definition candidates | 62 |
| Gaps | 141 |
| Open calls | 141 |

| Directory in `files.jsonl` | Indexed files |
| --- | ---: |
| `indexer` (`pin.ts`) | 1 |
| `src` | 15 |
| `src/syntax` | 10 |
| `test` | 10 |
| `test/support` | 2 |
| `indexer/patches` | 0 |
| `node_modules` | 0 |

## diff (0.4.0 -> 0.5.0, tool-version: 0.5.0)

Measured on 2026-12-04 on Linux x86-64. The old source is the tag `v0.4.0`,
`570db471b6c7f9ba748272ada763a46a4fed28e7`. The new source is the
0.5.0 preparation commit `9618bf8a6e6d08d863feb848a0052101edfc4790`. Both
sources were measured with Gosanja 0.5.0 and the adapters from that commit.

The Rust adapter was 0.5.0 (contract 0.8). Cargo and rustc were 1.99.1 and
the embedded analyser was `rust-analyzer 0.0.358+gosanja.2`. Both snapshots
validated with schema 0.9 and included base and syntax. Across two runs per
source, the relation and gap tables agreed byte for byte. The schema 0.8
diff lists `calls` and `test` under `not_compared`. The snapshots cover the
root workspace. The vendored analyser and the separate viewer workspace
contributed zero indexed files.

| Measure | 0.4.0 | 0.5.0 |
| --- | ---: | ---: |
| Indexed files | 97 | 108 |
| Entities | 3,898 | 4,286 |
| Relations | 56,375 | 61,134 |
| Source module pairs | 148 | 163 |
| Package layering violations | 0 | 0 |
| Unreferenced definition candidates | 4 | 6 |
| Gaps | 4,336 | 4,683 |
| Open calls | 454 | 511 |

The diff added 391 entities, removed three, changed five and rekeyed zero.
It added 4,838 relations and removed 79. The eleven added indexed files
belong to the structure policy CLI and shared structure graph, including
their tests. The largest new module direction is 151 references from
`crates/cli/src/structure` to `crates/schema/src/snapshot`. The package
checks used the current policy. For the earlier source, the check omitted
the new `gosanja-structure-graph` declaration and its two allowed directions
because that package is absent in 0.4.0.

The largest gap increase was 287 `opaque-region` rows, including 178 in
`crates/cli/tests/structure_policy.rs`. The largest per-file increase in
`open-call` gaps was 18 in `crates/cli/src/structure/policy.rs`. Three new
collision groups cover the shared graph's crate symbols and same-named CLI
test helpers. The additional unreferenced candidates, `refs` and `pattern` in
`crates/cli/src/structure/policy.rs`, are private Serde helpers. Serde calls
`refs` as the default for the relation list and `pattern` to deserialize
regular expressions. Both remain in use through those attributes.

### Go adapter (0.4.0 to 0.5.0)

Gosanja 0.5.0 used Go adapter 0.2.0 (contract 0.8), Go
`go1.27.3-X:nodwarf5` and embedded `scip-go 0.2.10+gosanja.1`. Both
`adapters/go` snapshots validated with schema 0.9 and included base and
syntax. Across two runs per source, the relation and gap tables agreed
byte for byte. The schema 0.8 diff lists `calls` under `not_compared`
and has no changed rows.

| Measure | 0.4.0 | 0.5.0 |
| --- | ---: | ---: |
| Indexed files | 36 | 36 |
| Entities | 548 | 548 |
| Relations | 6,711 | 6,711 |
| Source module pairs | 19 | 19 |
| Unreferenced definition candidates | 0 | 0 |
| Gaps | 149 | 149 |
| Open calls | 101 | 101 |

Directory and per-file gap counts agree across the measured sources. The
embedded scip-go module contributed zero indexed files. The gap counts are
101 `open-call`, 36 `unattributed-references`, 11 `overlapping-bodies`
and one `skipped-file` on each side.

### TypeScript adapter (0.4.0 to 0.5.0)

Gosanja 0.5.0 used TypeScript adapter 0.1.0 (contract 0.8), Node 26.14.0,
npm 11.21.3, TypeScript 6.0.3 and `scip-typescript 0.6.2+gosanja.9`.
Both `adapters/typescript` snapshots validated with schema 0.9 and included
base and syntax. Across two runs per source, the relation and gap tables
agreed byte for byte. The schema 0.8 diff lists `calls` under
`not_compared` and has no changed rows.

| Measure | 0.4.0 | 0.5.0 |
| --- | ---: | ---: |
| Indexed files | 38 | 38 |
| Entities | 1,754 | 1,754 |
| Relations | 5,486 | 5,486 |
| Source module pairs | 35 | 35 |
| Unreferenced definition candidates | 62 | 62 |
| Gaps | 141 | 141 |
| Open calls | 141 | 141 |

The file and gap distributions agree with the 0.4.0 introduction baseline.
The `node_modules` tree and `indexer/patches` contributed zero indexed files.

## diff (0.5.0 -> 0.6.0, tool-version: 0.6.0)

Measured on 2026-12-06 on Linux x86-64. The old source is `v0.5.0`,
`f5b024c9fbc5babbeb49b2d9cdf549455aec10c5`. The new source is the
0.6.0 preparation commit `dce56685ce5d68400e7d3983571684cdcba768cf`.
Both source archives were measured with Gosanja 0.6.0 and the adapters
from the preparation source. Each source in each scope was indexed twice.
All 12 snapshots validated with schema 0.9 and included base and syntax.
The repeats matched byte for byte for relations and gaps. The three
diff manifests and their tables validated against diff schema 0.8.

### Rust workspace (0.5.0 to 0.6.0)

Both sides used Rust adapter 0.6.0 (contract 0.8), Cargo and rustc
1.99.1, and `rust-analyzer 0.0.358+gosanja.3`. The separate viewer
workspace and the vendored analyser contributed zero indexed files.
The diff lists `calls` and `test` under `not_compared`.

| Measure | 0.5.0 | 0.6.0 |
| --- | ---: | ---: |
| Indexed files | 108 | 194 |
| Entities | 4,285 | 4,739 |
| Externals | 1,921 | 1,977 |
| Relations | 61,134 | 68,460 |
| Source module pairs | 210 | 263 |
| Package layering violations | 0 | 0 |
| Unreferenced definition candidates | 6 | 6 |
| Gaps | 4,682 | 5,444 |
| Open calls | 511 | 565 |

The diff added 1,340 entities, removed 886, changed 42 and rekeyed six.
It added 69 external rows and removed 13. It added 26,507 relation rows
and removed 19,181. The 980 rename candidates are suggestions from the
matcher. Most added and removed definitions are in the CLI and adapter
source splits and the separated adapter, CLI, core and schema test suites.
The file counts rose from 53 to 88 in `adapters/rust`, 12 to 38 in
`crates/cli`, 31 to 51 in `crates/core` and 7 to 12 in `crates/schema`.
The structure graph remained at five files.

Of the six matched entities whose keys differ, zero changed because
the analyser qualified a function-local item and six changed collision
ordinals. Two new gate examples, `check_authored_rust.rs` and
`check_cargo_declarations.rs`, inserted members ahead of five
`crate/` symbols and the command's `main()` in collision order. The
six matches retain the same definition files and name spans. Each
ordinal increased by two. Both sources already use the analyser with
function-local qualification. This isolates the code changes from the
producer upgrade.

Opaque regions rose from 4,134 to 4,837. File-level increases include
176 in the new core build-protocol tests and 136 in the new schema
snapshot tests. The old combined schema test file lost 293 when its
cases moved. Collision groups fell from 29 to 26. Unanchored records
rose from three to 11. The eight additions are test attributes in the
two gate examples.

The 0.5.0 column is a fresh reading of that source by the 0.6.0 tools.
The previous release entry used the older analyser and its own
reporting helpers.

### Go adapter (0.5.0 to 0.6.0)

Both `adapters/go` snapshots used Go adapter 0.2.1 (contract 0.8), Go
`go1.27.3-X:nodwarf5` and embedded `scip-go 0.2.10+gosanja.1`. The embedded
indexer's source contributed zero indexed files. The diff lists `calls`
under `not_compared`.

| Measure | 0.5.0 | 0.6.0 |
| --- | ---: | ---: |
| Indexed files | 36 | 46 |
| Entities | 548 | 548 |
| Externals | 507 | 507 |
| Relations | 6,711 | 6,711 |
| Source module pairs | 19 | 19 |
| Unreferenced definition candidates | 0 | 0 |
| Gaps | 149 | 159 |
| Open calls | 101 | 101 |

The 35 changed entity rows changed only their definition file. Nine
moved into preflight, admission or destination files under
`internal/base`, and 26 moved into command test files. The diff has no
added or removed relations. The ten additional files are three
`internal/base` files and seven command test files. Each has one more
per-file `unattributed-references` record. The dropped local reference
count stays at 7,868. All other gap kind totals agree.

### TypeScript adapter (0.5.0 to 0.6.0)

Both `adapters/typescript` snapshots used TypeScript adapter 0.1.1
(contract 0.8), Node 26.14.0, npm 11.21.3, TypeScript 6.0.3 and
`scip-typescript 0.6.2+gosanja.9`. Each input used its own lock while the
adapter and its compiler came from the preparation source. Neither
`node_modules` nor `indexer/patches` contributed indexed files. The diff
lists `calls` under `not_compared`.

| Measure | 0.5.0 | 0.6.0 |
| --- | ---: | ---: |
| Indexed files | 38 | 57 |
| Entities | 1,754 | 1,777 |
| Externals | 705 | 705 |
| Relations | 5,486 | 6,267 |
| Source module pairs | 35 | 35 |
| Unreferenced definition candidates | 62 | 62 |
| Gaps | 141 | 141 |
| Open calls | 141 | 141 |

The diff added 764 entities, removed 741 and changed two. The two
changed rows are the shorter `src/base.ts` and `src/project.ts` file
containers. The removed `test/base.test.ts` and `test/syntax.test.ts`
account for 712 removed entities. Their replacement directories account
for 727 additions. The diff added 1,639 relations and removed 858 while
the number of source module pairs stayed at 35. All gap rows are
`open-call`. Their total is unchanged, and their file distribution follows
the moved test and source owners.
