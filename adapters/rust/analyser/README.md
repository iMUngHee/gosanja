# rust-analyzer's libraries

The Rust adapter makes the base layer's index with rust-analyzer's libraries (`ra_ap_*` on
crates.io) at one pinned version, two of them patched. It is built with them and runs no
`rust-analyzer` of the host.

- `pin.toml`: the version, the upstream commit it was published from, checksums, the patch set
  and the compiler releases it was checked on.
- `rust-analyzer.lock`: the `Cargo.lock` of that upstream commit. Every package the libraries
  pull in is held at the version this file gives it; `pin.toml` lists the exceptions with their
  reasons.
- `vendor/`: `ra_ap_hir` and `ra_ap_ide` as published on crates.io with the patches applied.
  The root `Cargo.toml` patches them in. Do not edit these files: change a patch and run
  `scripts/analyser-pin.sh vendor`.
- `patches/`: the changes, one file per change and crate.
- `LICENSE-MIT`, `LICENSE-APACHE`: rust-analyzer's licence texts.

`vendor/` and `../src/index/scip.rs`, which follows the emitter of rust-analyzer's `scip`
command, derive from rust-analyzer, which is licensed under MIT OR Apache-2.0. The files the
patches modify are listed in `pin.toml`.

`scripts/analyser-pin.sh check`, which the gate runs, fails when `vendor/` is not the published
crates plus the patches, when Cargo would build anything else, or when a package of the
libraries' dependency closure is at a version that is neither rust-analyzer's nor a listed
exception.

## The patches

| File | What it does | Upstream |
| --- | --- | --- |
| `ra_ap_ide-1-static-index-files.patch` | a static index for a chosen list of files, and for the files of one crate | not sent |
| `ra_ap_hir-1-file-in-crate.patch` | a file that several crates compile is resolved in the crate asked for | not sent |
| `ra_ap_hir-2-file-in-include.patch` | every `include!` call of a crate with the path it names, and a file resolved as what one of them expands to, without a search through the whole expansion for each token | not sent |
| `ra_ap_ide-2-format-string-references.patch` | a name written inside a format string refers to its definition | https://github.com/rust-lang/rust-analyzer/pull/23717, closed without merging |
| `ra_ap_ide-3-function-item-scope.patch` | the compiler-proven owner of an item declared directly in a named function body, for the item and all it owns | not sent |
| `ra_ap_ide-4-tuple-fields.patch` | the definition of a tuple's field, which no token names, at the field's type | not sent |
| `ra_ap_ide-5-included-items.patch` | an item of an included file that holds other items is defined in that file, not at the `include!` | not sent |
| `ra_ap_ide-6-file-in-include.patch` | the index of a file for a chosen `include!` call | not sent |
| `ra_ap_ide-7-extern-crate.patch` | the crate that an `extern crate` line names is its root module, as on a path | not sent |

The symbols are not rust-analyzer's own. The adapter takes a definition's package and path from
its moniker and spells the symbol in `../src/index/scip/names.rs` and `../src/target.rs`, with the rule in
`docs/adapters/rust.md`. rust-analyzer's spelling names a file that two targets compile after one
of them where it is defined and after each where it is referred to, and calls every crate of a
`rust-project.json` a `lib/`. When a new version
writes the target in front of a path in another way, `target_and_path` in `names.rs` has to
follow; the tests beside it name each kind of target.

## Moving the pin

1. Choose the `ra_ap_*` version and find the rust-analyzer commit it was published from
   (`.cargo_vcs_info.json` inside any of the published crates).
2. Replace `rust-analyzer.lock` with that commit's `Cargo.lock` and update `version`,
   `upstream_commit`, `lock_sha256` and the `[crates]` checksums in `pin.toml`.
3. Change the `=` requirements in `adapters/rust/Cargo.toml`, then bring the root `Cargo.lock`
   to the versions `rust-analyzer.lock` gives (`cargo update --precise` per package), keeping
   an exception only where another crate of this workspace needs a newer one or an advisory
   forbids the locked one, and record each in `[exceptions]`.
4. Run `scripts/analyser-pin.sh vendor`. A patch that no longer applies is rewritten against
   the new source; a patch that upstream has merged is deleted. Put the hash it prints for
   each crate under `[vendored]`, the SHA-256 of each patch file under `[patches]` with the
   files it modifies in the comment above, and, when the licence texts changed upstream, the
   new files and their SHA-256 under `[licences]`. Raise `patch_set` when the set of patches
   changes for one version, and set it back to 1 for a new version.
5. Run `scripts/check.sh`, `scripts/check-live.sh` and `fixtures/regenerate.sh`. The core's
   goldens and `spec/examples` must come out unchanged: packages the core shares with the
   libraries move with the pin. A Rust fixture that changes is explained in the commit.
6. Check procedural-macro expansion on the lowest and highest compiler releases to be
   supported and update `toolchain_lowest` and `toolchain_highest`.
7. Set `VERSION` in `../src/index/load.rs`, which `scripts/analyser-pin.sh check` compares
   with `pin.toml`, regenerate the Rust fixtures (`fixtures/regenerate.sh`), whose indexes and
   manifests carry it, and record the change in `CHANGELOG.md`: the tool version every Rust
   snapshot reports changes.
8. Check the digests that depend on the regenerated bytes. Run the Rust calls fixture
   twice and verify its size and SHA-256 in `fixtures/rust-calls/NOTE.md`. A change to
   the indexer version in `fixtures/rust-basic/expected/manifest.json` also changes the
   snapshot ID. Follow the eight-file encoding in [the structure specification](../../../spec/structure.md)
   to verify the digest in `snapshot_identity_matches_the_rust_basic_golden_digest`
   in `crates/cli/tests/structure_policy/inputs.rs`. Run the gate on the updated examples.
