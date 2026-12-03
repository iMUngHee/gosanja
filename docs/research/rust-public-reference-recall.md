# Reference recall on ripgrep and memchr

This local measurement sampled 250 written identifier tokens from each of two public Rust
releases on 2026-12-04. After reviewing the target discrepancies against the source, the
ripgrep snapshot had the exact reference range and target at 91 of 92 eligible tokens.
The memchr snapshot had the range at all 61 eligible tokens and the exact target at
59. Both other memchr references pointed to collision groups containing the intended
definition. The missing ripgrep reference was a module name inside a macro template.
It was also absent from a second run's raw SCIP index.

## Inputs and method

| Corpus | Release commit | Tracked Rust files in the sampling frame | Indexed files |
| --- | --- | ---: | ---: |
| ripgrep 15.1.0 | `af60c2de9d85e7f3d81c78601669468cf02dabab` | 99 | 98 |
| memchr 2.7.6 | `9ba486e4ba7e865c0510305c5dacba73988d9f31` | 45 | 35 |

Release sources:
https://github.com/BurntSushi/ripgrep/releases/tag/15.1.0
and https://github.com/BurntSushi/memchr/tree/2.7.6.

The trial used Linux x86_64, Cargo 1.99.1 (5f94df478), rustc 1.99.1 (58cf8f9c3),
Gosanja 0.4.0 and its embedded rust-analyzer 0.0.358+gosanja.2. The engine and adapter
sources and lockfile at `c7a9cd4a0820049823bcc320cc3cdfc576378847` match the
`v0.4.0` tag. Each index requested `base,syntax` with default Cargo features. The ripgrep
lockfile came from the release. The memchr release did not contain a lockfile, so Cargo
generated one offline in the trial checkout. Their SHA-256 digests were:

```text
658928bef2455826a883322110547971bb4cf20302cbc79d554149dae27e18a8  ripgrep/Cargo.lock
9c4365b17d6655df8fe2dddec58d1c24fbad9003e6a5ee486bcc5bfd815c70c8  memchr/Cargo.lock
```

The frame came from tracked Rust files belonging to Cargo workspace members, with nested
workspaces and package-excluded paths omitted. It included files absent from the
snapshot. Tree-sitter 0.25.2 with the Rust grammar 0.24.0 found token positions and
syntactic regions. It did not resolve names. Tokens went into the `cfg`, macro, or
ordinary stratum in that order. The `cfg` stratum included conditional attributes, their
items and detected out-of-line modules, along with `cfg_if!` syntax. The macro stratum
covered arguments and templates. Stratum describes token placement. Conditional
activity was judged separately. The trial drew 40, 70 and 140 tokens per corpus without
replacement. Each draw used Python 3.14.8's random sampler over positions sorted by
path, line and byte column. Its seed was the SHA-256 of
`gosanja-reference-recall-v1/<corpus>/<stratum>` interpreted as an integer.

Targets were judged from source declarations, imports, receiver types and build
conditions before either snapshot was opened. On documented source pages, rustdoc's
`--generate-link-to-definition` links provided positive evidence when the text and byte
position aligned with the source. Tokens without a link were judged from source or left
unresolved. An eligible token was a written reference in the measured configuration
to a workspace definition with an independently established target. Definitions, locals
and generic parameters, external targets, inactive code, keywords and unresolved tokens
were excluded. References produced by expansion without a written token were outside
the frame.

The sample lists and first target labels were hashed before running Gosanja:

| Corpus | SHA-256 of sample list | SHA-256 of first target labels |
| --- | --- | --- |
| ripgrep | `8b4ccb201713ef309632d86fb95783040c6e168eb2bf90c30a1eaba2b74e6651` | `c275ee03bd38e0e92085600aa8904b67f5efe61f6f32ba15044b401db10f193b` |
| memchr | `29eaa1c2f95364872a558bd5ed474d69c5d4bd8ce023502441ffb6bcdb6bbada` | `1c508bcd1c8b10fa244636f313e9d9605e224d0f160e99c06c77eb9225f1815a` |

The comparison joined each token to snapshot `ref` sites by path and exact UTF-8 byte
range. It matched the target by definition or declaration position. An out-of-line
module could also match by module name and its independently identified source file.
An exact target was scored separately from a collision group containing that target.

## Observed counts and estimates

These are the counts after rechecking nine target discrepancies. The original labels
remain frozen. Intervals for individual strata use Wilson's method. The overall ratios
weight successes and eligible counts by the population-to-sample ratio of each stratum.
Overall 95% intervals use 10,000 within-stratum bootstrap resamples, with seed 501268.

| Corpus | Stratum | Frame tokens | Sample tokens | Eligible references | Exact site (95% interval) | Exact site and target (95% interval) |
| --- | --- | ---: | ---: | ---: | --- | --- |
| ripgrep | Ordinary | 43,563 | 140 | 41 | 41 (91.4–100%) | 41 (91.4–100%) |
| ripgrep | Macro | 7,702 | 70 | 36 | 35 (85.8–99.5%) | 35 (85.8–99.5%) |
| ripgrep | Cfg | 24,008 | 40 | 15 | 15 (79.6–100%) | 15 (79.6–100%) |
| memchr | Ordinary | 7,155 | 140 | 31 | 31 (89.0–100%) | 31 (89.0–100%) |
| memchr | Macro | 331 | 70 | 25 | 25 (86.7–100%) | 25 (86.7–100%) |
| memchr | Cfg | 11,569 | 40 | 5 | 5 (56.6–100%) | 3 (23.1–88.2%) |

| Corpus | Weighted site recall (95% interval) | Weighted exact-target recall (95% interval) |
| --- | --- | --- |
| ripgrep | 99.6% (98.6–100%) | 99.6% (98.6–100%) |
| memchr | 100% (all resamples contained only site matches) | 81.6% (60.2–100%) |

The memchr cfg stratum had five eligible tokens and accounts for about 61% of the
token frame. Both collision groups were sampled there. This explains the difference
between the raw ratio of 59/61 and the weighted estimate, as well as the wide interval.
The two unresolved memchr tokens were calls to `finder.iter` in a macro instantiated
with different types. Treating both as eligible misses lowers weighted exact-target
recall to 69.0%, from 81.6% when they are left out.

| Excluded from the recall denominator | ripgrep | memchr |
| --- | ---: | ---: |
| Local variables and parameters | 79 | 105 |
| External targets | 47 | 28 |
| Inactive cfg or macro branch | 0 | 10 |
| Definition names | 14 | 9 |
| Keywords and built-in syntax | 11 | 33 |
| Tokens with no source-reference semantics | 7 | 2 |
| Unresolved targets | 0 | 2 |
| Total | 158 | 189 |

With the labels frozen before indexing, the exact-target counts were 88/90 for ripgrep
and 53/61 for memchr. The respective weighted estimates were 98.3% (95.3–100%) and
80.7% (59.3–99.3%). After rechecking the source, there were 91 matching and zero
confirmed incorrect published internal target pairs in ripgrep, and 59 matching
and zero confirmed incorrect pairs in memchr. Those counts cover pairs with a
judgeable endpoint. The two memchr collision groups and one occurrence of `Self` were
unscored for precision. The unweighted Wilson lower bounds for the scored pairs
were 95.9% and 93.9% respectively.

## What explains the discrepancies

- **Macro template, missing site.** At ripgrep `crates/core/messages.rs:94`, the first
  `messages` in `crate::messages::messages()` refers to the module declared in
  `crates/core/main.rs:12`. The exact token range was absent in the snapshot. On the
  raw SCIP run, the only occurrence covering that line was the enclosing
  module's definition. The ordinary function declaration on line 101 also had a
  `crate` reference at its source location, which served as a control.
- **Macro names, ambiguous target.** At memchr `src/arch/all/twoway.rs:813,839`, the
  calls to `assert_suffix_max!` and `assert_suffix_min!` have exact sites. Their
  respective later definitions at lines 800 and 791 share symbol strings with earlier
  same-named definitions. Each snapshot edge goes to a collision group containing
  both definitions. The conditionally compiled test code was active in the trial.
- **Trait declaration and concrete implementation.** Six memchr labels named the
  `Pointer` trait's `as_usize` or `distance` declaration. The snapshot named the
  implementation for `*const T`. Source inspection confirmed the receiver type.
  The rechecked table accepts either anchor for these six sites.
- **Initial label errors.** The `follow_links` token in ripgrep `walk.rs:636` is the
  initializer's `WalkParallel` field. Two other tokens initially marked external
  name the workspace methods `ignore::Match::is_none` and `grep_matcher::Match::start`.
  The latter receiver uses the searcher's `Range` alias. All three snapshot targets
  matched the source on reinspection.

The recheck was informed by the snapshot and is not an independent replication. The
trial covers two crates in one build configuration. It provides no estimate for
generated-only references, and no sampled written token could be independently
confirmed as targeting a generated-only definition. The sampling intervals do not
include uncertainty in the token frame or manual labels. The [third-party Callix
comparison](indexer-experience-scip.md#c-testing-practice) used a different denominator,
including generated code, so its estimates are not directly comparable. The earlier
[Rust adapter record](rust-adapter-measurements.md#reference-recall) covers a 19-line
synthetic fixture and confirms that locals are deliberately excluded from the snapshot.

## Commands and checks

In the commands below, `SRC` is a release checkout. Set `DOC`, `OUT` and `RAW` to paths
outside that checkout and use the pinned trial executables for `GOSANJA` and `RUST_ADAPTER`.
The trial passed `--workspace` when producing ripgrep documentation. Rustdoc links
were collected before the index command.

```sh
RUSTC_BOOTSTRAP=1 RUSTDOCFLAGS='-Z unstable-options --generate-link-to-definition' \
  CARGO_TARGET_DIR="$DOC" cargo +1.99.1 doc --locked --no-deps --document-private-items

RUSTUP_TOOLCHAIN=1.99.1 CARGO_BUILD_JOBS=2 "$GOSANJA" index \
  --adapter "$RUST_ADAPTER" --root "$SRC" --out "$OUT" --layers base,syntax
RUSTUP_TOOLCHAIN=1.99.1 "$GOSANJA" validate "$OUT" --root "$SRC"

RUSTUP_TOOLCHAIN=1.99.1 CARGO_BUILD_JOBS=2 "$RUST_ADAPTER" index \
  --root "$SRC" --out "$RAW" --layers base,syntax
```

Both snapshots validated with exit 0 and their manifests recorded both requested
layers as present. Ripgrep's `globset` bench requires the unstable `test` feature,
so the adapter's Cargo check reported E0554 on stable and the syntax layer emitted
98 `test-unknown` gaps. The check did not change the selected toolchain or exclude
the bench to get a different result.

For the missing ripgrep token, a reader using SCIP 0.10.0 and protobuf 3.7.2 counted
all raw occurrences whose ranges covered the specified source lines:

```text
crates/core/messages.rs:94   1 occurrence, 0 non-definition occurrences
crates/core/messages.rs:101  3 occurrences, 1 non-definition occurrence
```
