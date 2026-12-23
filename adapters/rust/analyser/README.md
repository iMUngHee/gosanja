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
| `ra_ap_ide-2-format-string-references.patch` | a name written inside a format string refers to its definition | https://github.com/rust-lang/rust-analyzer/pull/23717, closed without merging |
| `ra_ap_ide-3-function-item-scope.patch` | the compiler-proven owner of a const or free function declared directly in a named function body | not sent |
| `ra_ap_ide-4-target-free-symbols.patch` | a symbol does not name its Cargo target, as before rust-analyzer f074879d | not for upstream |

rust-analyzer f074879d puts the Cargo target in front of every symbol (`lib/`, `bin/<name>/`,
`test/<name>/`). A file that two targets compile is then defined under one target's name and
referred to under both, so the other target's references lose their definition; and a crate
of a `rust-project.json`, which the split index uses, is always a `lib/`.
`ra_ap_ide-4-target-free-symbols.patch` keeps the target out of the symbols. It can go once
the adapter names definitions itself in a way that settles both cases.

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
