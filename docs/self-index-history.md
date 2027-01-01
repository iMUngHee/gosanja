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

## diff (0.6.0 -> 0.7.0, tool-version: 0.7.0)

Measured on 2026-12-07 on Linux x86-64. The old source is `v0.6.0`,
`be405151da629eca14a631ed33ee43f55f724906`. The new source is the
0.7.0 preparation commit `90ace4964393d7cab9a674f12a076b2a9049c6d7`.
Both source archives were measured with Gosanja 0.7.0 and the adapters
from the preparation source. Each source in each scope was indexed twice
with separate caches. All 12 longitudinal snapshots validated against
their source roots with schema 0.9 and included base and syntax. The
three diff manifests and their tables validated against diff schema 0.8.

### Rust workspace (0.6.0 to 0.7.0)

Both sides used Rust adapter 0.7.0 (contract 0.8), Cargo and rustc
1.99.1, and `rust-analyzer 0.0.358+gosanja.3`. The separate viewer
workspace and the vendored analyser contributed zero indexed files.
The diff lists `calls` and `test` under `not_compared`. Relations and
gaps matched byte for byte between runs on each input.

| Measure | 0.6.0 | 0.7.0 |
| --- | ---: | ---: |
| Indexed files | 194 | 216 |
| Entities | 4,739 | 5,466 |
| Externals | 1,977 | 2,037 |
| Relations | 68,460 | 78,768 |
| Source module pairs | 172 | 218 |
| Package layering violations | 0 | 0 |
| Unreferenced definition candidates | 6 | 6 |
| Gaps | 5,444 | 5,790 |
| Open calls | 565 | 624 |

The diff added 848 entities, removed 121, changed 140 and rekeyed eight.
It added 66 external rows and removed six. It added 12,365 relation rows
and removed 2,057. The matcher produced 117 rename candidates.
CLI files rose from 38 to 44, core files from 51 to 57 and schema files
from 12 to 22. Those packages gained support for scoped composition,
bundles and diff coverage. The Rust adapter stayed at 88 indexed files
and the structure graph at five.

All eight matched rekeys preserve their definition files and name
spans. The new `composition.rs` integration test added a member to
the core `crate/` collision group ahead of five matched tests whose
ordinals rose by one. The new `bundle_cli.rs` and `comparison_bundle.rs`
integration tests added two members to the CLI group ahead of three
matched tests whose ordinals rose by two.

Opaque regions rose from 4,837 to 5,123. The 42 regions that disappeared
from the core identity module appear in the schema identity module.
The new comparison bundle test contributes 41 opaque regions, and the
core bundle module gained 26. The 59 additional open calls include six
each in CLI report attachment, core bundle and publication, and schema
diff pairing. Collision groups rose from 26 to 27. The five overlapping
bodies and 11 unanchored rows are unchanged in count. The six
unreferenced candidates have the same keys on both sides.

### Go adapter (0.6.0 to 0.7.0)

Both sides used Go adapter 0.2.1 (contract 0.8), Go
`go1.27.3-X:nodwarf5` and embedded `scip-go 0.2.10+gosanja.1`. The embedded
indexer's source contributed zero indexed files. The diff lists `calls`
under `not_compared`.

| Measure | 0.6.0 | 0.7.0 |
| --- | ---: | ---: |
| Indexed files | 46 | 46 |
| Entities | 548 | 548 |
| Externals | 507 | 507 |
| Relations | 6,711 | 6,711 |
| Source module pairs | 19 | 19 |
| Unreferenced definition candidates | 0 | 0 |
| Gaps | 159 | 159 |
| Open calls | 101 | 101 |

Four Go test files changed. The diff has zero changed rows. Relations
and gaps matched byte for byte between runs on each input. The two
sources have identical gap rows, including 46 `unattributed-references`,
11 `overlapping-bodies` and one `skipped-file` alongside the open calls.
Each side dropped 7,868 local references.

### TypeScript adapter (0.6.0 to 0.7.0)

Both sides used TypeScript adapter 0.1.1 (contract 0.8), Node 26.14.0,
npm 11.21.3, TypeScript 6.0.3 and `scip-typescript 0.6.2+gosanja.9`.
Each input used its own lock while the adapter and compiler came from
the preparation source. Neither `node_modules` nor `indexer/patches`
contributed indexed files. The diff lists `calls` under `not_compared`.

| Measure | 0.6.0 | 0.7.0 |
| --- | ---: | ---: |
| Indexed files | 57 | 57 |
| Entities | 1,777 | 1,777 |
| Externals | 705 | 705 |
| Relations | 6,267 | 6,267 |
| Source module pairs | 35 | 35 |
| Unreferenced definition candidates | 62 | 62 |
| Gaps | 141 | 141 |
| Open calls | 141 | 141 |

Two TypeScript test files changed. The only diff row records the
`test/write-isolation.live.ts` file entity growing from 124 to 125
lines. All 141 gap rows are `open-call`. One call site in that file
moved down one line. Relations and gaps matched byte for byte between
runs on each input. Each side dropped 5,243 local references.

### Four-scope baseline (0.7.0)

The preparation archive was indexed with `--scope rust=.`,
`--scope go=adapters/go`, `--scope typescript=adapters/typescript` and
`--scope typescript=viewer/web`. Adapter discovery was restricted to the
three preparation adapters above. The scoped manifest records
`rust-analyzer 0.0.358+gosanja.3`, `scip-go 0.2.10+gosanja.1` and
`scip-typescript 0.6.2+gosanja.9` for both TypeScript scopes.

The viewer web dependencies came from the preparation lock. The
preparation viewer's two production WebAssembly modules supplied the
web and map declarations, generated with `wasm-bindgen 0.2.130`.
The TypeScript adapter ran its own pinned TypeScript 6.0.3 compiler for
both TypeScript scopes. Generated binding files and dependencies
contributed zero indexed files. The separate viewer Rust workspace is
outside this baseline.

Both schema 0.10 snapshots validated against the preparation archive
and included base and syntax in every scope. The 1.1 bundle packed
from the first snapshot also validated against that archive. It contains
the graph without embedded sources or a structure report. The two
independent captures had identical relation and gap rows and agreed on
file and primary definition counts for each owner. A primary definition
is an entity with a definition site.

| Scope | Indexed files | Primary definitions | Gaps |
| --- | ---: | ---: | ---: |
| `rust@.` | 216 | 5,130 | 5,790 |
| `go@adapters/go` | 46 | 539 | 159 |
| `typescript@adapters/typescript` | 57 | 1,749 | 141 |
| `typescript@viewer/web` | 79 | 3,729 | 1,852 |
| Total | 398 | 11,147 | 7,942 |

The composed graph contains 11,794 entities, 4,956 externals and
106,495 relations. The viewer web scope contributes 1,849 `open-call`
and three `symbol-collision` gaps.

## diff (0.7.0 -> 0.7.1, tool-version: 0.7.1)

Measured on 2026-12-07 on Linux x86-64. The old source is `v0.7.0`,
`1ff95b472c471c40604e92a38158827d0cf156ab`. The new source is the
0.7.1 preparation commit `a088626c5924a62227a150016c7c3b92d24ff51a`.
Both archives used Gosanja 0.7.1 and explicit adapters from that
commit. Every input was indexed twice with fresh outputs and caches,
requesting base and syntax without embedded source or a structure report.

All 20 snapshots validated with schema 0.9 against their source roots
and contained the base and syntax layers. Within each of the ten inputs,
the two runs produced byte-identical relation and gap tables. Each of the
five schema 0.8 diff manifests and its four JSONL tables passed schema
validation.

### Rust workspace (0.7.0 to 0.7.1)

Both sides used Rust adapter 0.7.1 (contract 0.8), Cargo and rustc
1.99.1, and `rust-analyzer 0.0.358+gosanja.3`. The separate viewer
workspace and vendored analyser contributed zero indexed files. The diff
lists `calls` and `test` under `not_compared`.

| Measure | 0.7.0 | 0.7.1 |
| --- | ---: | ---: |
| Indexed files | 216 | 216 |
| Entities | 5,466 | 5,466 |
| Externals | 2,037 | 2,037 |
| Relations | 78,768 | 78,768 |
| Source module pairs | 218 | 218 |
| Package layering violations | 0 | 0 |
| Unreferenced definition candidates | 6 | 6 |
| Gaps | 5,790 | 5,790 |
| Open calls | 624 | 624 |

The diff emits one removal and one addition for the `support` module in
`crates/cli/tests/structure_policy/support.rs`, with its 13 import
relations removed and added at the same endpoints. The module has the
same key (`cargo:gosanja:support/~2`), kind, and definition range in both
snapshots. Its compiler symbol names the corresponding package version.
The one-character synthetic manifest update changes the file's SHA-256.
The [diff pairing rule](../spec/diff.md#identity-across-the-two-snapshots)
pairs members of collision groups only when their file digest, kind, and
name range match. The repeated comparison produced the same diff bytes.

Rechecking the 0.6.0 to 0.7.0 Rust pair with the same pairing code
reproduced the published totals and found the same removal and addition
for this module and its 13 import relations. All gap counts are stable
in the 0.7.1 comparison, including 5,123 opaque regions and 27
symbol-collision groups.

### Go adapter (0.7.0 to 0.7.1)

Both sides used Go adapter 0.2.1 (contract 0.8), Go
`go1.27.3-X:nodwarf5`, and embedded `scip-go 0.2.10+gosanja.1`. The embedded
indexer and vendor directories contributed zero indexed files. The diff
lists `calls` under `not_compared`.

| Measure | 0.7.0 | 0.7.1 |
| --- | ---: | ---: |
| Indexed files | 46 | 46 |
| Entities | 548 | 548 |
| Externals | 507 | 507 |
| Relations | 6,711 | 6,711 |
| Source module pairs | 19 | 19 |
| Unreferenced definition candidates | 0 | 0 |
| Gaps | 159 | 159 |
| Open calls | 101 | 101 |

The diff has zero changed rows. Files, entities, externals, relations,
syntax, and gaps matched byte for byte between releases. The gap rows
include 46 unattributed references, 11 overlapping bodies, and one
skipped file alongside the open calls. Both sides dropped 7,868 local
references.

### TypeScript adapter (0.7.0 to 0.7.1)

Both sides used TypeScript adapter 0.1.1 (contract 0.8), Node 26.14.0,
npm 11.21.3, TypeScript 6.0.3, and `scip-typescript 0.6.2+gosanja.9`.
Each input used its own lock. Dependency files and indexer patches
contributed zero indexed files. The diff lists `calls` under
`not_compared`.

| Measure | 0.7.0 | 0.7.1 |
| --- | ---: | ---: |
| Indexed files | 57 | 57 |
| Entities | 1,777 | 1,777 |
| Externals | 705 | 705 |
| Relations | 6,267 | 6,267 |
| Source module pairs | 35 | 35 |
| Unreferenced definition candidates | 62 | 62 |
| Gaps and open calls | 141 | 141 |

The diff has zero changed rows. Files, entities, externals, relations,
syntax, and gaps matched byte for byte between releases. Each side
dropped 5,243 local references.

### Viewer Rust workspace (reference)

The input root was `viewer/` on each side. Both inputs used the Rust
toolchain and adapter above. The 97 indexed files belong to the five
viewer packages. The diff lists `calls` and `test` under `not_compared`.

| Measure | 0.7.0 | 0.7.1 |
| --- | ---: | ---: |
| Indexed files | 97 | 97 |
| Entities | 5,352 | 5,397 |
| Primary definitions | 4,994 | 5,034 |
| Externals | 1,520 | 1,526 |
| Relations | 54,487 | 55,020 |
| Source directory pairs | 56 | 56 |
| Unreferenced definition candidates | 4 | 4 |
| Gaps | 3,516 | 3,571 |
| Open calls | 1,132 | 1,152 |

The diff added 48 entities, removed three, and changed 86. It added six
external rows and added 652 relation rows while removing 119. The two
rename candidates are alternatives for the former `SummaryGapKind.kind`
field. The source directory pairs and unreferenced candidate keys stayed
the same.

Opaque regions rose from 2,368 to 2,403, led by the map routing search
(14 more) and the viewer query bindings (10 more). Open calls rose by 20,
including 12 in `web-wasm/src/session.rs`. The six overlapping bodies
and ten symbol-collision groups stayed the same in count. Dropped local
references increased from 24,985 to 25,202.

### Viewer web package (reference)

The input root was `viewer/web` on each side. Both inputs used the
TypeScript tool described above and installed their own package locks.
Each archive's locked viewer build supplied its own production web and
map WebAssembly bindings, generated with `wasm-bindgen 0.2.130`.
The dependencies and generated bindings contributed zero indexed files.
The diff lists `calls` under `not_compared`.

| Measure | 0.7.0 | 0.7.1 |
| --- | ---: | ---: |
| Indexed files | 79 | 82 |
| Entities | 4,003 | 4,201 |
| Primary definitions | 3,729 | 3,910 |
| Externals | 1,707 | 1,754 |
| Relations | 14,749 | 15,458 |
| Source module pairs | 17 | 18 |
| Unreferenced definition candidates | 1,287 | 1,372 |
| Gaps | 1,852 | 1,895 |
| Open calls | 1,849 | 1,892 |

The diff added 346 entities, removed 148, and changed 66. It added 50
external rows and removed three, added 1,065 relation rows and removed
356, and produced 349 rename candidates. The new indexed files are
`src/i18n/gap-help-copy.ts`, `src/panels/gap-help.tsx`, and
`src/ui/shortcut.ts`. The additional module pair runs from `src/app`
to `src/ui`.

Open calls accounted for all 43 additional gaps. The source reader's
`src/panels/source-code.tsx` gained 16, the new
`src/panels/gap-help.tsx` contributed 13, and the compound-map workspace
gained seven. Symbol collisions stayed at three. Dropped local references
increased from 27,525 to 28,374.

## diff (0.7.1 -> 0.8.0, tool-version: 0.8.0)

Measured on 2026-12-23 on Linux x86-64. The old source is `v0.7.1`,
`a5d9a4b63430b444cb71d025355ce6bf0774c0a3`. The new source is the
0.8.0 preparation commit `ab292c9eb49247a10a9e72232250bd41cd37f466`.
Both archives used Gosanja 0.8.0 and explicit adapters from that
commit. Every input was indexed twice with fresh outputs and caches,
requesting base and syntax without embedded source or a structure report.

All 12 snapshots validated with schema 0.9 against their source roots
and contained the base and syntax layers. Within each of the six inputs,
the two runs produced byte-identical file, entity, external, relation,
syntax and gap tables. Repeating each diff gave the same bytes. The diffs
have schema 0.10.

Keys and coverage differ from those of the 0.7.1 tools, so the 0.7.1
columns below differ from the entry above for the same source. Each
section says what the new tools changed on it.

### Rust workspace (0.7.1 to 0.8.0)

Both sides used Rust adapter 0.8.0 (contract 0.8), Cargo and rustc
1.99.1, and `rust-analyzer 0.0.373+gosanja.4`. The separate viewer
workspace and vendored analyser contributed zero indexed files. The diff
lists `calls` and `test` under `not_compared`.

| Measure | 0.7.1 | 0.8.0 |
| --- | ---: | ---: |
| Indexed files | 216 | 222 |
| Entities | 5,544 | 5,711 |
| Externals | 2,019 | 2,072 |
| Relations | 81,633 | 84,216 |
| Source module pairs | 283 | 290 |
| Package layering violations | 0 | 0 |
| Unreferenced definition candidates | 73 | 76 |
| Gaps | 5,717 | 5,912 |
| Open calls | 93 | 94 |

The diff added 194 entities, removed 27 and changed 96. It added 58
external rows and removed five, added 3,555 relation rows and removed
972, and produced 48 rename candidates. The six new files are
`target.rs`, `index/scip/names.rs`, `syntax/locals.rs` and
`syntax/std_macros.rs` of the Rust adapter and two of its integration
tests. All seven new module pairs are in the Rust adapter: five lead to
or from the new `target` module, and two lead from `index` to `lib` and to
`syntax`, the latter from a test.

Opaque regions rose from 5,608 to 5,802, led by the tests in
`index/scip/tests.rs` (47 more) and `syntax/std_macros.rs` (32). The
five overlapping bodies and 11 unanchored rows are unchanged in count.
The three new unreferenced candidates are tuple fields in
`syntax/std_macros.rs`, which patterns and constructors use without
naming them.

On the 0.7.1 source, the 0.7.1 tools recorded 5,466 entities, 78,768
relations and 624 open calls. The new adapter defines the 94 tuple fields,
follows calls of local closures and into the arguments of standard macros,
and names each Cargo target. The 27 symbol-collision groups are gone. The
unreferenced candidates rose from six to 73 because 67 tuple fields joined
them.

### Go adapter (0.7.1 to 0.8.0)

Both sides used Go adapter 0.3.0 (contract 0.8), Go
`go1.27.3`, and embedded `scip-go 0.2.10+gosanja.1`. The embedded
indexer and vendor directories contributed zero indexed files. The diff
lists `calls` under `not_compared`.

| Measure | 0.7.1 | 0.8.0 |
| --- | ---: | ---: |
| Indexed files | 46 | 46 |
| Entities | 548 | 552 |
| Externals | 507 | 526 |
| Relations | 6,711 | 6,792 |
| Source module pairs | 19 | 19 |
| Unreferenced definition candidates | 0 | 0 |
| Gaps | 74 | 74 |
| Open calls | 16 | 16 |

The diff added four entities and changed six, all in the outline of the
syntax layer, its contract type and its tests. It added 19 external and
81 relation rows and removed none. The gap rows include 46 unattributed
references, 11 overlapping bodies and one skipped file on both sides.

The previous adapter recorded 101 open calls on the 0.7.1 source. The 85
that went are calls of closures bound in the same function.

### TypeScript adapter (0.7.1 to 0.8.0)

Both sides used TypeScript adapter 0.2.0 (contract 0.8), Node 26.14.0,
npm 11.21.3, TypeScript 6.0.3, and `scip-typescript 0.6.2+gosanja.10`.
Each input used its own lock. Dependency files and indexer patches
contributed zero indexed files. The diff lists `calls` under
`not_compared`.

| Measure | 0.7.1 | 0.8.0 |
| --- | ---: | ---: |
| Indexed files | 57 | 57 |
| Entities | 1,777 | 1,819 |
| Externals | 700 | 700 |
| Relations | 6,067 | 6,094 |
| Source module pairs | 35 | 35 |
| Unreferenced definition candidates | 62 | 62 |
| Gaps and open calls | 23 | 23 |

The diff added 42 entities and changed seven. Forty of the additions are
in `test/engine.test.ts` and two in `src/syntax/positions.ts`. It added 27
relation rows and removed none.

On the 0.7.1 source, the 0.7.1 tools recorded 6,267 relations and 141
open calls. The new adapter binds calls of globals and merged names, and
a call no longer refers to every interface that shares its callee's name.

## diff (0.8.0 -> 0.9.0, tool-version: 0.9.0)

Measured on 2026-12-31 on Linux x86-64. The old source is `v0.8.0`,
`306e4eeb4f911ccec83f180f0afc8e52b8bb5790`. The new source is the
0.9.0 release source commit `2882e5679c61b0555141a588b086b9944c425eb1`.
Gosanja 0.9.0 and the explicit adapters from the new source indexed
both archives with base and syntax, without embedded source or a
structure report. Each run had a fresh cache and output directory.

All 12 snapshots validated against their source roots with schema 0.9
and both requested layers present. Repeating the six measurements and
the three diffs gave byte-identical outputs. The diffs use schema 0.10.

### Rust workspace (0.8.0 to 0.9.0)

Both sides used Rust adapter 0.9.0 (contract 0.8), Cargo and rustc
1.99.1, and `rust-analyzer 0.0.373+gosanja.4`. The separate viewer
workspace and vendored analyser contributed zero indexed files. The diff
lists `calls` and `test` under `not_compared`.

| Measure | 0.8.0 | 0.9.0 |
| --- | ---: | ---: |
| Indexed files | 222 | 231 |
| Entities | 5,711 | 5,929 |
| Externals | 2,072 | 2,089 |
| Relations | 84,216 | 87,981 |
| Source module pairs | 290 | 315 |
| Package layering violations | 0 | 0 |
| Unreferenced definition candidates | 76 | 76 |
| Gaps | 5,912 | 6,177 |
| Open calls | 94 | 97 |

The diff added 227 entities, removed nine and changed 125. It added 18
external rows and removed one, added 4,259 relation rows and removed
494, and produced 12 rename candidates. The nine new files cover path
handling and Windows tests in the Rust adapter, the CLI's comparison
summary and structure review with their tests, and the shared comparison
type in the core.

Of the 25 new source module pairs, 12 involve the Rust adapter's new
`path` module. Its `ownership` module now also refers to `lib`. Six pairs
lead from the CLI's `snapshot` module to the comparison, schema and
structure graph modules. The other six involve the core's new
`comparison` module.

Opaque regions rose from 5,802 to 6,054. The largest increases were in
the CLI tests for structure review (63) and the diff summary (58).
The ten additional unanchored rows are in Windows-only code on this
Linux run. Four more open calls in tests and one fewer in the core's
`publish` module account for the change in open calls. The five
overlapping bodies are unchanged in count.

### Go adapter (0.8.0 to 0.9.0)

Both sides used Go adapter 0.3.0 (contract 0.8), Go
`go1.27.3-X:nodwarf5`, and embedded `scip-go 0.2.10+gosanja.1`.
The embedded indexer and vendor directories contributed zero indexed
files. The diff lists `calls` under `not_compared`.

| Measure | 0.8.0 | 0.9.0 |
| --- | ---: | ---: |
| Indexed files | 46 | 46 |
| Entities | 552 | 552 |
| Externals | 526 | 526 |
| Relations | 6,792 | 6,792 |
| Source module pairs | 19 | 19 |
| Unreferenced definition candidates | 0 | 0 |
| Gaps | 74 | 74 |
| Open calls | 16 | 16 |

The Go module did not change. The diff has no entity, external or
relation changes and no rename candidates. The other gaps are 46
unattributed references, 11 overlapping bodies and one skipped file.

### TypeScript adapter (0.8.0 to 0.9.0)

Both sides used TypeScript adapter 0.3.0 (contract 0.8), Node 26.14.0,
npm 11.21.3, TypeScript 6.0.3, and `scip-typescript 0.6.2+gosanja.12`.
Each input used its own lock. Dependency files and indexer patches
contributed zero indexed files. The diff lists `calls` under
`not_compared`.

| Measure | 0.8.0 | 0.9.0 |
| --- | ---: | ---: |
| Indexed files | 57 | 59 |
| Entities | 1,819 | 1,858 |
| Externals | 700 | 700 |
| Relations | 6,094 | 6,229 |
| Source module pairs | 35 | 36 |
| Unreferenced definition candidates | 62 | 62 |
| Gaps and open calls | 23 | 23 |

The diff added 72 entities, removed 33 and changed 12. It added 181
relation rows and removed 46. External rows did not change. The two
new files are `src/source-names.ts` and `test/file-identity.test.ts`.
The new source naming module refers to `paths` and `vendor.d`, and
`base` no longer refers directly to `vendor.d`.

## diff (0.9.0 -> 0.10.0, tool-version: 0.10.0)

Measured on 2026-12-31 on Linux x86-64. The old source is `v0.9.0`,
`5fe70095cf514305e14db1e45a7fcb3bbbd0e0e2`. The new source is the
0.10.0 release source commit `67c8f155969067869567d79ac9854841ac1cc1cc`.
Gosanja 0.10.0 and the explicit adapters from the new source indexed
both archives with base and syntax, without embedded source or a
structure report. Each run had a fresh cache and output directory.

All 12 snapshots validated against their source roots with schema 0.11
and both requested layers present. Repeating the 6 measurements and
the 3 diffs gave byte-identical outputs. The diffs use schema 0.12.
The old column measures 0.9.0 with the new adapters. For example, the
Go adapter now assigns file-level imports to their packages, and the
Rust adapter records platform exclusions.

### Rust workspace (0.9.0 to 0.10.0)

Both sides used Rust adapter 0.10.0 (contract 0.9), Cargo and rustc
1.99.1, and `rust-analyzer 0.0.373+gosanja.4` on
`x86_64-unknown-linux-gnu`. The separate viewer workspace and vendored
analyser contributed zero indexed files. The diff lists `calls` and
`test` under `not_compared`.

| Measure | 0.9.0 | 0.10.0 |
| --- | ---: | ---: |
| Indexed files | 230 | 246 |
| Entities | 5,928 | 6,388 |
| Externals | 2,089 | 2,215 |
| Relations | 87,906 | 96,110 |
| Source module pairs | 315 | 336 |
| Package layering violations in the selected build | 0 | 0 |
| Unreferenced definition candidates | 76 | 77 |
| Gaps | 6,194 | 6,669 |
| Open calls | 104 | 108 |

The diff added 485 entities, removed 25 and changed 235. It added 141
external rows and removed 15, added 9,018 relation rows and removed 814,
and produced 41 rename candidates. The Rust adapter gained 6 files and
the CLI gained 11 and lost `structure/input.rs`. Of the 22 new module
pairs, 17 involve the CLI's `impact` or shared `input` module. The other
5 link the adapter to the schema. The adapter's `build` module no longer
refers to `result`.

The table applies the 0.10.0 policy to both snapshots. Each has 15
`build-constraint` gaps covering the Windows test file and 14 ranges
in other files. The 0.9.0 policy leaves 15 holds on the old snapshot.
The 0.10.0 policy sets `selected-builds-only = true` and leaves no holds
on either snapshot. This checks only the selected Linux build.

Opaque regions rose from 6,054 to 6,526. The two largest increases were
83 in the CLI's impact tests and 77 in its structure tests across builds.
The impact tests and `syntax/test_gate.rs` each gained 2 open calls.
The latter lost one overlapping body, leaving 4 in the workspace.
Unanchored rows stayed at 16. The extra unreferenced candidate is
`Items::node`, called inside the `nested!` macro in `syntax/test_gate.rs`.

### Go adapter (0.9.0 to 0.10.0)

Both sides used Go adapter 0.4.0 (contract 0.9), Go 1.27.3 on
`linux-amd64` and embedded `scip-go 0.2.10+gosanja.2`. The embedded
indexer and vendor trees contributed zero files. The diff lists
`calls` under `not_compared`.

| Measure | 0.9.0 | 0.10.0 |
| --- | ---: | ---: |
| Indexed files | 46 | 51 |
| Entities | 552 | 627 |
| Externals | 526 | 660 |
| Relations | 6,937 | 7,938 |
| Source module pairs | 19 | 21 |
| Unreferenced definition candidates | 0 | 0 |
| Gaps | 28 | 35 |
| Open calls | 16 | 22 |

The diff added 77 entities, removed 2 and changed 20. It added 134
external rows and 1,021 relation rows, removed 20 relation rows and
produced 3 rename candidates. Of the 5 new files, 3 are in
`internal/load`, one handles targets in `internal/base` and one tests
build selection in the command. Both `internal/base` and `internal/syntax`
now refer to `internal/load`.

Four new open calls are in `internal/load/load.go` and 2 in the command's
`main.go`. One more overlapping body in `internal/env/env.go` brings the
total to 12. Both builds skip `live_test.go` under its build constraint.

### TypeScript adapter (0.9.0 to 0.10.0)

Both sides used TypeScript adapter 0.4.0 (contract 0.9), Node 26.14.0,
npm 11.21.3, TypeScript 6.0.3 and `scip-typescript 0.6.2+gosanja.16`.
Each input used its own lock. Both include `indexer/pin.ts` and exclude
dependencies and indexer patches. The diff lists `calls` under
`not_compared`.

| Measure | 0.9.0 | 0.10.0 |
| --- | ---: | ---: |
| Indexed files | 59 | 62 |
| Entities | 1,858 | 1,923 |
| Externals | 700 | 705 |
| Relations | 6,235 | 6,519 |
| Source module pairs | 36 | 36 |
| Unreferenced definition candidates | 62 | 63 |
| Gaps and open calls | 11 | 11 |

The diff added 72 entities, removed 7 and changed 24. It added 5 external
rows and 297 relation rows, removed 13 relation rows and produced no
rename candidates. The 3 new files test constructors, the automatic JSX
runtime and large sources. The source module pairs stayed the same.
The extra unreferenced candidate is the `.json` property in
`src/syntax/layer.ts`. The code reads the table by file extension, so
there is no direct reference to that property.

## diff (0.10.0 -> 0.11.0, tool-version: 0.11.0)

Measured on 2026-12-31 on Linux x86-64. The old source is `v0.10.0`,
`3140de9a8a33c618042bd04569534d4645a00d2f`. The new source is the
0.11.0 release source commit `59a6225af5e2548a367f9c3f4850aa8a016e5a75`.
Gosanja 0.11.0 and the explicit adapters built from the new source
indexed both archives with base and syntax. Each run used a fresh
cache and output directory and omitted embedded sources and structure
reports. The snapshot schema is 0.11 and the diff schema is 0.12.

All 12 snapshots validated against their source roots with both
requested layers present. Repeating each of the 6 measurements and
the 3 diffs produced byte-identical outputs.

### Rust workspace (0.10.0 to 0.11.0)

Both sides used Rust adapter 0.11.0 (contract 0.9), Cargo and rustc
1.99.1, and `rust-analyzer 0.0.373+gosanja.4` on
`x86_64-unknown-linux-gnu`. The separate viewer workspace and vendored
analyser contributed zero indexed files. The diff lists `calls` and
`test` under `not_compared`.

| Measure | 0.10.0 | 0.11.0 |
| --- | ---: | ---: |
| Indexed files | 246 | 250 |
| Entities | 6,388 | 6,516 |
| Externals | 2,215 | 2,219 |
| Relations | 96,110 | 98,364 |
| Source module pairs | 336 | 336 |
| Package layering violations in the selected build | 0 | 0 |
| Unreferenced definition candidates | 77 | 77 |
| Gaps | 6,669 | 6,849 |
| Open calls | 108 | 108 |

The diff added 132 entities, removed 4 and changed 48. It added 4
external rows and 2,423 relation rows, removed 169 relation rows and
found 7 rename candidates. All 4 new files belong to the CLI. Two
implement policy drafting and test classification. Two test these
behaviours. The sets of source module pairs and unreferenced candidates
stayed the same after ignoring line movement.

All 180 additional gaps are opaque regions. The new test files for
test marks and policy drafts account for 64 and 52 of them. The draft
implementation accounts for 47. Both snapshots have 16 unanchored
rows, 15 skipped files or regions and 4 overlapping bodies. The package
check covers the selected Linux build.

### Go adapter (0.10.0 to 0.11.0)

Both sources used Go adapter 0.4.0 (contract 0.9), Go 1.27.3 on
`linux-amd64` and embedded `scip-go 0.2.10+gosanja.2`. Neither the
embedded indexer nor the vendor tree contributed files. The diff lists
`calls` under `not_compared`.

| Measure | 0.10.0 | 0.11.0 |
| --- | ---: | ---: |
| Indexed files | 51 | 51 |
| Entities | 627 | 627 |
| Externals | 660 | 660 |
| Relations | 7,938 | 7,938 |
| Source module pairs | 21 | 21 |
| Unreferenced definition candidates | 0 | 0 |
| Gaps | 35 | 35 |
| Open calls | 22 | 22 |

The Go sources did not change. The diff found no changes or rename
candidates. Both snapshots have 12 overlapping bodies and one skipped
file in addition to the 22 open calls.

### TypeScript adapter (0.10.0 to 0.11.0)

Both sources used TypeScript adapter 0.4.1 (contract 0.9), Node 26.14.0,
npm 11.21.3, TypeScript 6.0.3 and `scip-typescript 0.6.2+gosanja.20`.
Each input used its own lock. Both include `indexer/pin.ts` and exclude
dependencies and indexer patches. The diff lists `calls` under
`not_compared`.

| Measure | 0.10.0 | 0.11.0 |
| --- | ---: | ---: |
| Indexed files | 62 | 66 |
| Entities | 2,085 | 2,129 |
| Externals | 707 | 707 |
| Relations | 6,639 | 6,896 |
| Source module pairs | 36 | 36 |
| Unreferenced definition candidates | 64 | 64 |
| Gaps and open calls | 10 | 10 |

The diff added 44 entities and 257 relations. It removed or changed
none and found no external changes or rename candidates. The 4 new
files test accessors, assignment patterns, the identity of literal
members across projects and members of inline types. The module pairs,
gap counts and unreferenced candidates stayed the same.

The 0.10.0 source has more entities here than in the previous release
measurement. The new indexer records members of inline types that the
previous one missed. Both columns here use that same new indexer.

## diff (0.11.0 -> 0.11.1, tool-version: 0.11.1)

Measured on 2026-12-31 on Linux x86-64. The old source is `v0.11.0`,
`b7e8aea3db0720f5db43b43cb212db8fdfa57a41`. The new source is the
0.11.1 release source commit `97257103a61c66d1713bff7494ec7e0851d51683`.
Gosanja 0.11.1 and the explicit adapters built from the new source
indexed both archives with base and syntax. Each run used a fresh
cache and output directory and omitted embedded sources and structure
reports. The snapshot schema is 0.11 and the diff schema is 0.12.

All 12 snapshots validated against their source roots with both
requested layers present. Repeating each of the 6 measurements and
the 3 diffs produced byte-identical outputs.

### Rust workspace (0.11.0 to 0.11.1)

Both sides used Rust adapter 0.11.1 (contract 0.9), Cargo and rustc
1.99.1, and `rust-analyzer 0.0.373+gosanja.4` on
`x86_64-unknown-linux-gnu`. The separate viewer workspace and vendored
analyser contributed zero indexed files. The diff lists `calls` and
`test` under `not_compared`.

| Measure | 0.11.0 | 0.11.1 |
| --- | ---: | ---: |
| Indexed files | 250 | 251 |
| Entities | 6,516 | 6,530 |
| Externals | 2,219 | 2,219 |
| Relations | 98,364 | 98,861 |
| Source module pairs | 336 | 336 |
| Package layering violations in the selected build | 0 | 0 |
| Unreferenced definition candidates | 77 | 77 |
| Gaps | 6,849 | 6,905 |
| Open calls | 108 | 108 |

The diff added 15 entities, removed 1 and changed 18. It added 552
relation rows, removed 55 and found no rename candidates. One external
row was added and one removed. The new file,
`crates/cli/src/structure/report/steps.rs`, writes what resolves a
held structure check. Of the other new definitions, one is split out
of the text report. The rest shorten the Rust adapter's compile errors
or test the two changes. The sets of source module pairs and
unreferenced candidates stayed the same after ignoring line movement.

All 56 additional gaps are opaque regions, 38 of them in integration
tests. The new file accounts for 9 and the adapter's compile
diagnostics for 9.
Both snapshots have 16 unanchored rows, 15 skipped files or regions
and 4 overlapping bodies. The package check covers the selected Linux
build.

### Go adapter (0.11.0 to 0.11.1)

Both sources used Go adapter 0.4.0 (contract 0.9), Go 1.27.3 on
`linux-amd64` and embedded `scip-go 0.2.10+gosanja.2`. Neither the
embedded indexer nor the vendor tree contributed files. The diff lists
`calls` under `not_compared`.

| Measure | 0.11.0 | 0.11.1 |
| --- | ---: | ---: |
| Indexed files | 51 | 51 |
| Entities | 627 | 627 |
| Externals | 660 | 660 |
| Relations | 7,938 | 7,938 |
| Source module pairs | 21 | 21 |
| Unreferenced definition candidates | 0 | 0 |
| Gaps | 35 | 35 |
| Open calls | 22 | 22 |

The Go sources did not change. The diff found no changes or rename
candidates. Both snapshots have 12 overlapping bodies and one skipped
file in addition to the 22 open calls.

### TypeScript adapter (0.11.0 to 0.11.1)

Both sources used TypeScript adapter 0.4.2 (contract 0.9), Node 26.14.0,
npm 11.21.3, TypeScript 6.0.3 and `scip-typescript 0.6.2+gosanja.21`.
Each input used its own lock. Both include `indexer/pin.ts` and exclude
dependencies and indexer patches. The diff lists `calls` under
`not_compared`.

| Measure | 0.11.0 | 0.11.1 |
| --- | ---: | ---: |
| Indexed files | 66 | 66 |
| Entities | 2,104 | 2,106 |
| Externals | 713 | 713 |
| Relations | 6,950 | 6,966 |
| Source module pairs | 36 | 36 |
| Unreferenced definition candidates | 42 | 42 |
| Gaps and open calls | 10 | 15 |

The diff added 3 entities, removed 1 and changed 1. It added 40
relation rows, removed 24 and found no external changes or rename
candidates. All of them are in `test/type-members.test.ts`, whose cases
now share one helper. The 5 additional open calls are the calls of the
function that this helper returns.

The 0.11.0 source has 25 fewer entities and 22 fewer unreferenced
candidates here than in the previous release measurement. The new
indexer gives a member of an object literal the definition of the
union member it stands for, where the previous one recorded a
definition of its own. Both columns here use that same new indexer.

## diff (0.11.1 -> 0.12.0, tool-version: 0.12.0)

Measured on 2026-12-31 on Linux x86-64. The old source is `v0.11.1`,
`184538c608a379d25480a420486ea9efc36fa5d8`. The new source is the
0.12.0 release source commit `25774d194e88b03dbcdd84c58ecb6131415dd396`.
Gosanja 0.12.0 and the explicit adapters built from the new source
indexed both archives with base and syntax. Each run used a fresh
cache and output directory and omitted embedded sources and structure
reports. The snapshot schema is 0.11 and the diff schema is 0.12.

All 12 snapshots validated against their source roots with both
requested layers present. Repeating each of the 6 measurements and
the 3 diffs produced byte-identical outputs.

### Rust workspace (0.11.1 to 0.12.0)

Both sides used Rust adapter 0.12.0 (contract 0.9), Cargo and rustc
1.99.1, and `rust-analyzer 0.0.373+gosanja.5` on
`x86_64-unknown-linux-gnu`. The separate viewer workspace and vendored
analyser contributed zero indexed files. The diff lists `calls` and
`test` under `not_compared`.

| Measure | 0.11.1 | 0.12.0 |
| --- | ---: | ---: |
| Indexed files | 256 | 261 |
| Entities | 6,574 | 6,712 |
| Externals | 2,224 | 2,297 |
| Relations | 99,808 | 101,677 |
| Source module pairs | 336 | 336 |
| Package layering violations in the selected build | 0 | 0 |
| Unreferenced definition candidates | 77 | 80 |
| Gaps | 7,016 | 7,128 |
| Open calls | 108 | 108 |

The diff added 142 entities, removed 4 and changed 81. It added 73
externals and 2,156 relations, removed 287 relations and found 7 rename
candidates. The 5 new files belong to the Rust adapter. They track
source files and compilation contexts, handle included files and test
both behaviours. The set of source module pairs stayed the same.
The 3 new unreferenced candidates are tuple fields of `View::Of` and
`View::Unit` in `adapters/rust/src/index/scip/part.rs`. The match on
`View` reads all 3 by position.

Opaque regions grew by 112, including 37 in the SCIP tests and 18 each
in the source inventory and CLI review tests. Both snapshots have
108 open calls, 17 unanchored rows, 15 skipped files or regions and
4 overlapping bodies. The package check covers the selected Linux build.

The 0.11.1 source has 5 more indexed files than in the previous release
measurement. Both columns here use the new adapter, which follows
`include!` into `build/cli.rs`, `build/diff.rs`, `build/world.rs`,
`cache/cli.rs` and `tokens/protocol.rs` under `crates/cli/tests/`.

### Go adapter (0.11.1 to 0.12.0)

Both sources used Go adapter 0.4.0 (contract 0.9), Go 1.27.3 on
`linux-amd64` and embedded `scip-go 0.2.10+gosanja.2`. Neither the
embedded indexer nor the vendor tree contributed files. The diff lists
`calls` under `not_compared`.

| Measure | 0.11.1 | 0.12.0 |
| --- | ---: | ---: |
| Indexed files | 51 | 51 |
| Entities | 627 | 627 |
| Externals | 660 | 660 |
| Relations | 7,938 | 7,938 |
| Source module pairs | 21 | 21 |
| Unreferenced definition candidates | 0 | 0 |
| Gaps | 35 | 35 |
| Open calls | 22 | 22 |

The Go sources did not change. The diff found no changes or rename
candidates. Both snapshots have 12 overlapping bodies and one skipped
file in addition to the 22 open calls.

### TypeScript adapter (0.11.1 to 0.12.0)

Both sources used TypeScript adapter 0.5.0 (contract 0.9), Node 26.14.0,
npm 11.21.3, TypeScript 6.0.3 and `scip-typescript 0.6.2+gosanja.21`.
Each input used its own lock. Both include `indexer/pin.ts` and exclude
dependencies and indexer patches. The diff lists `calls` under
`not_compared`.

| Measure | 0.11.1 | 0.12.0 |
| --- | ---: | ---: |
| Indexed files | 66 | 68 |
| Entities | 2,106 | 2,217 |
| Externals | 713 | 724 |
| Relations | 6,966 | 7,126 |
| Source module pairs | 36 | 36 |
| Unreferenced definition candidates | 42 | 42 |
| Gaps and open calls | 15 | 15 |

The diff added 111 entities, 11 externals and 160 relations, changed
9 entities and found no removals or rename candidates. The two new
files are `src/project/inventory.ts`, which finds sources outside the
selected projects, and `test/base/unobserved.test.ts`, which tests that
inventory. The module pairs and unreferenced candidates stayed the same.

## diff (0.12.0 -> 0.13.0, tool-version: 0.13.0)

Measured on 2026-12-31 on Linux x86-64. The old source is `v0.12.0`,
`f53ee815bc52f1c203008c2351a61c62a1a016f6`. The new source is the
0.13.0 release source commit `ff86ae588fddf51eb239c5383cf9f9183f505e6a`.
Gosanja 0.13.0 and the explicit adapters built from the new source
indexed both archives with base and syntax. Each run used a fresh
cache and output directory and omitted embedded sources and structure
reports. The snapshot schema is 0.11 and the diff schema is 0.12.

All 12 snapshots validated against their source roots with both
requested layers present. Repeating each of the 6 measurements and
the 3 diffs produced byte-identical outputs.

### Rust workspace (0.12.0 to 0.13.0)

Both sides used Rust adapter 0.13.0 (contract 0.9), Cargo and rustc
1.99.1, and `rust-analyzer 0.0.373+gosanja.6` on
`x86_64-unknown-linux-gnu`. The separate viewer workspace and vendored
analyser contributed zero indexed files. The diff lists `calls` and
`test` under `not_compared`.

| Measure | 0.12.0 | 0.13.0 |
| --- | ---: | ---: |
| Indexed files | 261 | 266 |
| Entities | 6,712 | 6,882 |
| Externals | 2,297 | 2,330 |
| Relations | 101,677 | 104,870 |
| Source module pairs | 336 | 341 |
| Package layering violations in the selected build | 0 | 0 |
| Unreferenced definition candidates | 80 | 80 |
| Gaps | 7,128 | 7,427 |
| Open calls | 108 | 108 |

The diff added 176 entities, removed 6 and changed 27. It added 33
externals and 3,352 relations, removed 159 relations and found 6 rename
candidates. The 5 new files implement the cycle split calculation, the
two CLI commands and their tests. Of the 5 new source module pairs,
4 are within `gosanja-structure-graph` and one connects the CLI to its
cycle calculation. The same 80 definitions have no recorded references
in both snapshots. The package check covers the selected Linux build.

Opaque regions grew from 6,984 to 7,283. There are 300 more macro
calls across 10 files, including 113 in the cycle listing tests and
75 in the diagram tests. One `write!` left the impact renderer when
`Count` moved to the shared CLI code. Each side has 108 open calls,
17 unanchored rows, 15 skipped files or regions and 4 overlapping bodies.

### Go adapter (0.12.0 to 0.13.0)

Both sources used Go adapter 0.4.0 (contract 0.9), Go 1.27.3 on
`linux-amd64` and embedded `scip-go 0.2.10+gosanja.2`. Neither the
embedded indexer nor the vendor tree contributed files. The diff lists
`calls` under `not_compared`.

| Measure | 0.12.0 | 0.13.0 |
| --- | ---: | ---: |
| Indexed files | 51 | 51 |
| Entities | 627 | 627 |
| Externals | 660 | 660 |
| Relations | 7,938 | 7,938 |
| Source module pairs | 21 | 21 |
| Unreferenced definition candidates | 0 | 0 |
| Gaps | 35 | 35 |
| Open calls | 22 | 22 |

The Go sources did not change. The diff found no changes or rename
candidates. Both snapshots have 12 overlapping bodies and one skipped
file in addition to the 22 open calls.

### TypeScript adapter (0.12.0 to 0.13.0)

Both sources used TypeScript adapter 0.5.0 (contract 0.9), Node 26.14.0,
npm 11.21.3, TypeScript 6.0.3 and `scip-typescript 0.6.2+gosanja.21`.
Each input used its own lock. Both include `indexer/pin.ts` and exclude
dependencies and indexer patches. The diff lists `calls` under
`not_compared`.

| Measure | 0.12.0 | 0.13.0 |
| --- | ---: | ---: |
| Indexed files | 68 | 68 |
| Entities | 2,217 | 2,217 |
| Externals | 724 | 724 |
| Relations | 7,126 | 7,126 |
| Source module pairs | 36 | 36 |
| Unreferenced definition candidates | 42 | 42 |
| Gaps and open calls | 15 | 15 |

The TypeScript sources did not change. The diff found no changes or
rename candidates. All 15 gaps on each side are open calls.

## diff (0.13.0 -> 0.14.0, tool-version: 0.14.0)

Measured on 2027-01-01 on Linux x86-64. The old source is `v0.13.0`,
`3b326716dd9cc6616ba57d3f1744e1ef24b3e444`. The new source is the
0.14.0 release source commit `87953b87bf2c6ed2ba28e2b70ab1ac20367b8755`.
Gosanja 0.14.0 and the explicit adapters built from the new source
indexed both archives with base and syntax. Each run used a fresh
cache and output directory and omitted embedded sources and structure
reports. The snapshot schema is 0.11 and the diff schema is 0.12.

All 12 snapshots validated against their source roots with both
requested layers present. Repeating each of the 6 measurements and
the 3 diffs produced byte-identical outputs.

### Rust workspace (0.13.0 to 0.14.0)

Both sides used Rust adapter 0.14.0 (contract 0.9), Cargo and rustc
1.99.1, and `rust-analyzer 0.0.373+gosanja.6` on
`x86_64-unknown-linux-gnu`. The separate viewer workspace and vendored
analyser contributed zero indexed files. The diff lists `calls` and
`test` under `not_compared`.

| Measure | 0.13.0 | 0.14.0 |
| --- | ---: | ---: |
| Indexed files | 266 | 277 |
| Entities | 6,882 | 7,028 |
| Externals | 2,330 | 2,344 |
| Relations | 104,870 | 107,414 |
| Source module pairs | 341 | 371 |
| Package layering violations in the selected build | 0 | 0 |
| Unreferenced definition candidates | 80 | 81 |
| Gaps | 7,427 | 7,613 |
| Open calls | 108 | 108 |

The diff added 292 entities, removed 146 and changed 74. It added 15
externals and removed one, added 6,187 relations and removed 3,643,
and found 156 rename candidates. Most of this is code that moved
inside the core so that its modules no longer form a cycle. The
comparison behind `gosanja diff` is now the module `changes` with
6 files that were under `diff`, and `names`, `outline` and `source`
came out of `write` and `sidecar`. The other new files hold the account
that an index run prints, the rule that refuses cycles, and tests.

There are 39 new source module pairs, and 9 are gone. Of the new ones,
4 lead from the CLI to `changes`, `names` and `source`, and the others
start in the core. The new unreferenced candidate is a tuple field in
the account of an index run. Three more are the fields of
`CompareError`, which moved from `diff` to `changes`. The package check
covers the selected Linux build.

Opaque regions grew from 7,283 to 7,469, all of them macro calls. Tests
have 141 more and the other code 45, of which 38 are in the code that
prints the account. Each side has 108 open calls, 17 unanchored rows,
15 skipped files or regions and 4 overlapping bodies.

### Go adapter (0.13.0 to 0.14.0)

Both sources used Go adapter 0.4.0 (contract 0.9), Go 1.27.3 on
`linux-amd64` and embedded `scip-go 0.2.10+gosanja.2`. Neither the
embedded indexer nor the vendor tree contributed files. The diff lists
`calls` under `not_compared`.

| Measure | 0.13.0 | 0.14.0 |
| --- | ---: | ---: |
| Indexed files | 51 | 51 |
| Entities | 627 | 627 |
| Externals | 660 | 660 |
| Relations | 7,938 | 7,938 |
| Source module pairs | 21 | 21 |
| Unreferenced definition candidates | 0 | 0 |
| Gaps | 35 | 35 |
| Open calls | 22 | 22 |

The Go sources did not change. The diff found no changes or rename
candidates. Both snapshots have 12 overlapping bodies and one skipped
file in addition to the 22 open calls.

### TypeScript adapter (0.13.0 to 0.14.0)

Both sources used TypeScript adapter 0.5.0 (contract 0.9), Node 26.14.0,
npm 11.21.3, TypeScript 6.0.3 and `scip-typescript 0.6.2+gosanja.21`.
Each input used its own lock. Both include `indexer/pin.ts` and exclude
dependencies and indexer patches. The diff lists `calls` under
`not_compared`.

| Measure | 0.13.0 | 0.14.0 |
| --- | ---: | ---: |
| Indexed files | 68 | 68 |
| Entities | 2,217 | 2,217 |
| Externals | 724 | 724 |
| Relations | 7,126 | 7,126 |
| Source module pairs | 36 | 36 |
| Unreferenced definition candidates | 42 | 42 |
| Gaps and open calls | 15 | 15 |

The TypeScript sources did not change. The diff found no changes or
rename candidates. All 15 gaps on each side are open calls.

## diff (0.14.0 -> 0.15.0, tool-version: 0.15.0)

Measured on 2027-01-01 on Linux x86-64. The old source is `v0.14.0`,
`5d987b4822140984dbf78865c7a4781e5798a761`. The new source is the
0.15.0 release source commit `9c218af46934cfcb72caa55a0f52e710afee25ff`.
Gosanja 0.15.0 and the explicit adapters built from the new source
indexed both archives with base and syntax. Each run used a fresh
cache and output directory and omitted embedded sources and structure
reports. The snapshot schema is 0.11 and the diff schema is 0.12.

All 12 snapshots validated against their source roots with both
requested layers present. Repeating each of the 6 measurements and
the 3 diffs produced byte-identical outputs.

### Rust workspace (0.14.0 to 0.15.0)

Both sides used Rust adapter 0.15.0 (contract 0.9), Cargo and rustc
1.99.1, and `rust-analyzer 0.0.374+gosanja.1` on
`x86_64-unknown-linux-gnu`. The separate viewer workspace and vendored
analyser contributed zero indexed files. The diff lists `calls` and
`test` under `not_compared`.

| Measure | 0.14.0 | 0.15.0 |
| --- | ---: | ---: |
| Indexed files | 277 | 278 |
| Entities | 7,028 | 7,082 |
| Externals | 2,344 | 2,347 |
| Relations | 107,414 | 108,285 |
| Source module pairs | 371 | 372 |
| Package layering violations in the selected build | 0 | 0 |
| Unreferenced definition candidates | 81 | 81 |
| Gaps | 7,613 | 7,661 |
| Open calls | 108 | 108 |

The diff added 58 entities, removed 4 and changed 44. It added 13
externals and removed 10, added 1,034 relations and removed 163, and
found one rename candidate. The new file, `discover/nested.rs`, finds
the projects below the root that other adapters read, and holds 24 of
the added entities. It makes the one new source module pair, from the
CLI's `discover` to the core's `graph`, with which it checks a path.
In the Rust adapter, 11 of the added entities tell a macro crate that
Cargo left out from one that is missing. The rename candidate is
there, `unusable` to `absence`. The other 3 removed entities allowed a
lint exception that the viewer no longer needs. The list of
unreferenced candidates did not change. The package check covers the
selected Linux build.

Opaque regions grew from 7,469 to 7,517, all of them macro calls. Files
under `tests/` have 22 more and the other files 26, of which 18 are in
`discover`. Each side has 108 open calls, 17 unanchored rows, 15
skipped files or regions and 4 overlapping bodies.

### Go adapter (0.14.0 to 0.15.0)

Both sources used Go adapter 0.4.1 (contract 0.9), Go 1.27.3 on
`linux-amd64` and embedded `scip-go 0.2.10+gosanja.3`. Neither the
embedded indexer nor the vendor tree contributed files. The diff lists
`calls` under `not_compared`.

| Measure | 0.14.0 | 0.15.0 |
| --- | ---: | ---: |
| Indexed files | 51 | 51 |
| Entities | 627 | 627 |
| Externals | 660 | 660 |
| Relations | 7,938 | 7,938 |
| Source module pairs | 21 | 21 |
| Unreferenced definition candidates | 0 | 0 |
| Gaps | 35 | 35 |
| Open calls | 22 | 22 |

Outside the embedded indexer, only version numbers and the text of one
test changed. The diff found no changes or rename candidates. Both
snapshots have 12 overlapping bodies and one skipped file in addition
to the 22 open calls.

### TypeScript adapter (0.14.0 to 0.15.0)

Both sources used TypeScript adapter 0.5.1 (contract 0.9), Node 26.14.0,
npm 11.21.3, TypeScript 6.0.3 and `scip-typescript 0.6.2+gosanja.22`.
Each input used its own lock. Both include `indexer/pin.ts` and exclude
dependencies and indexer patches. The diff lists `calls` under
`not_compared`.

| Measure | 0.14.0 | 0.15.0 |
| --- | ---: | ---: |
| Indexed files | 68 | 68 |
| Entities | 2,217 | 2,218 |
| Externals | 724 | 725 |
| Relations | 7,126 | 7,139 |
| Source module pairs | 36 | 36 |
| Unreferenced definition candidates | 42 | 42 |
| Gaps and open calls | 15 | 10 |

The adapter's own sources did not change; the correction is in a patch
of the indexer. The diff added 3 entities, removed 2 and changed one,
all in `test/type-members.test.ts`. It added 47 relations and removed
34, added one external and found 2 rename candidates. In 5 places the
test called a function that a helper had returned in an object. It now
calls a declared function there, so 5 open calls are gone. All
remaining gaps are open calls.

## diff (0.15.0 -> 0.16.0, tool-version: 0.16.0)

Measured on 2027-01-01 on Linux x86-64. The old source is `v0.15.0`,
`b9ed31d17251d6fba6a067f0a09f029700ca46f4`. The new source is the
0.16.0 release source commit `ec0e4612d0a01055ce3494710f5536ef469acd56`.
Gosanja 0.16.0 and the explicit adapters built from the new source
indexed both archives with base and syntax. Each run used a fresh
cache and output directory and omitted embedded sources and structure
reports. The snapshot schema is 0.11 and the diff schema is 0.12.

All 12 snapshots validated against their source roots with both
requested layers present. Repeating each of the 6 measurements and
the 3 diffs produced byte-identical outputs.

### Rust workspace (0.15.0 to 0.16.0)

Both sides used Rust adapter 0.16.0 (contract 0.9), Cargo and rustc
1.99.1, and `rust-analyzer 0.0.374+gosanja.1` on
`x86_64-unknown-linux-gnu`. The separate viewer workspace and vendored
analyser contributed zero indexed files. The diff lists `calls` and
`test` under `not_compared`.

| Measure | 0.15.0 | 0.16.0 |
| --- | ---: | ---: |
| Indexed files | 278 | 278 |
| Entities | 7,082 | 7,092 |
| Externals | 2,347 | 2,348 |
| Relations | 108,285 | 108,390 |
| Source module pairs | 372 | 372 |
| Package layering violations in the selected build | 0 | 0 |
| Unreferenced definition candidates | 81 | 81 |
| Gaps | 7,661 | 7,673 |
| Open calls | 108 | 108 |

The diff added 10 entities, removed none and changed 15. It added 2
externals and removed one, added 142 relations and removed 37, and
found no rename candidates. The change is in `gosanja impact`, which
follows a file that other code takes as a value. The list of
unreferenced candidates did not change. The package check covers the
selected Linux build.

Opaque regions grew from 7,517 to 7,529, all of them macro calls: 9 in
files under `tests/` and 3 in the other files. Each side has 108 open
calls, 17 unanchored rows, 15 skipped files or regions and 4
overlapping bodies.

### Go adapter (0.15.0 to 0.16.0)

Both sources used Go adapter 0.5.0 (contract 0.9), Go 1.27.3 on
`linux-amd64` and embedded `scip-go 0.2.10+gosanja.3`. Neither the
embedded indexer nor the vendor tree contributed files. The diff lists
`calls` under `not_compared`.

| Measure | 0.15.0 | 0.16.0 |
| --- | ---: | ---: |
| Indexed files | 51 | 60 |
| Entities | 627 | 801 |
| Externals | 660 | 695 |
| Relations | 7,938 | 9,238 |
| Source module pairs | 21 | 25 |
| Unreferenced definition candidates | 0 | 0 |
| Gaps | 35 | 37 |
| Open calls | 22 | 23 |

The new package `internal/calls` compiles the module and reads which
calls the compiler made direct. It has 8 of the 9 new files and makes
the 4 new source module pairs: the command uses it, and it uses
`internal/base`, `internal/contract` and `internal/scipindex`. The diff
added 174 entities, removed none and changed 11. It added 35 externals
and 1,321 relations, removed 21 relations and found no rename
candidates. The new snapshot has 13 overlapping bodies, one more than
the old one, and one skipped file on each side.

### TypeScript adapter (0.15.0 to 0.16.0)

Both sources used TypeScript adapter 0.6.0 (contract 0.9), Node 26.14.0,
npm 11.21.3, TypeScript 6.0.3 and `scip-typescript 0.6.2+gosanja.23`.
Each input used its own lock. Both include `indexer/pin.ts` and exclude
dependencies and indexer patches. The diff lists `calls` under
`not_compared`.

| Measure | 0.15.0 | 0.16.0 |
| --- | ---: | ---: |
| Indexed files | 68 | 81 |
| Entities | 2,218 | 2,586 |
| Externals | 725 | 798 |
| Relations | 7,139 | 8,434 |
| Source module pairs | 36 | 44 |
| Unreferenced definition candidates | 42 | 61 |
| Gaps and open calls | 10 | 15 |

The 13 new files are the reader of Svelte and Astro components with its
part of the syntax layer, the ranges that the module observer and the
syntax layer share, and tests. The diff added 386 entities, removed 18
and changed 32. It added 79 externals and removed 6, added 1,451
relations and removed 156, and found 16 rename candidates. `svelte` and
`@astrojs/astro2tsx` are new packages. Of the 8 new source module pairs,
4 lead to `src/components`, 2 start there and 2 lead to `src/ranges`.

The 19 new unreferenced candidates are properties that the TypeScript
compiler, the indexer, a sort or a destructuring reads, a class whose
`new` counts for its constructor, two methods that the indexer calls
through an interface, and names in the declarations of foreign modules.
All gaps are open calls.

## diff (0.16.0 -> 0.17.0, tool-version: 0.17.0)

Measured on 2027-01-01 on Linux x86-64. The sources are `v0.16.0`
(`0aa686833c509c8e3e4ee79aed60521419646911`) and the 0.17.0 engine
and adapter source commit `4c76f660118216224979efa30b1d247176a476de`.
Gosanja 0.17.0 and its explicit adapters indexed both Git archives with
base and syntax, without sources or structure reports. Each run used
a separate cache and output directory. The snapshot schema is 0.11,
the diff schema 0.12 and the adapter contract 0.9.

All 12 snapshots validated against their roots with both requested
layers present. Both runs of each snapshot and each of the 3 diffs
produced byte-identical output.

### Rust workspace (0.16.0 to 0.17.0)

Both sources used Rust adapter 0.17.0, Cargo and rustc 1.99.1 and
`rust-analyzer 0.0.374+gosanja.1` on `x86_64-unknown-linux-gnu`.
The separate viewer workspace and the vendored analyser contributed
no files. The diff excludes `calls` and `test`.

| Measure | 0.16.0 | 0.17.0 |
| --- | ---: | ---: |
| Indexed files | 278 | 280 |
| Entities | 7,092 | 7,137 |
| Externals | 2,348 | 2,353 |
| Relations | 108,390 | 109,006 |
| Source module pairs | 372 | 373 |
| Unreferenced definition candidates | 81 | 84 |
| Gaps | 7,673 | 7,719 |
| Open calls | 108 | 108 |

The two new files implement `gosanja context` in the CLI. The diff
adds 45 entities, 5 externals and 616 relations, changes 8 entities
and removes nothing. It finds no rename candidates. The impact module
uses the structure command's verified module membership to group
references by responsibility. This is the sole new source module pair.
The three new unreferenced candidates are the payload fields of the
module, folder and file variants of `Part`. The label formatter reads
all three by destructuring them.

Opaque regions rose from 7,529 to 7,575. The added regions are in
the two context files (22), the input reader (1) and CLI tests (23).
Both runs report 108 open calls, 17 unanchored rows, 15 skipped files
or regions and 4 overlapping bodies.

### Go and TypeScript adapters (0.16.0 to 0.17.0)

Both adapter trees are unchanged. The Go module used adapter 0.5.0,
Go 1.27.3 on linux-amd64 and embedded `scip-go 0.2.10+gosanja.3`.
The TypeScript package used adapter 0.6.0, Node 26.14.0, npm 11.21.3,
TypeScript 6.0.3 and `scip-typescript 0.6.2+gosanja.23` with each
archive's own lock. Both diffs exclude `calls` and show zero entity,
external or relation changes and no rename candidates.

| Measure | Go 0.16.0 | Go 0.17.0 | TypeScript 0.16.0 | TypeScript 0.17.0 |
| --- | ---: | ---: | ---: | ---: |
| Indexed files | 60 | 60 | 81 | 81 |
| Entities | 801 | 801 | 2,586 | 2,586 |
| Externals | 695 | 695 | 798 | 798 |
| Relations | 9,238 | 9,238 | 8,434 | 8,434 |
| Source module pairs | 25 | 25 | 44 | 44 |
| Unreferenced definition candidates | 0 | 0 | 61 | 61 |
| Gaps | 37 | 37 | 15 | 15 |
| Open calls | 23 | 23 | 15 | 15 |

The remaining Go gaps are 13 overlapping bodies and one skipped file.
All TypeScript gaps are open calls.
