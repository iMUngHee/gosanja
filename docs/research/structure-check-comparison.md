# What do structure checks notice when a forbidden dependency is added?

Tools that read imports find an import that breaks a rule, in seconds and with less setup than a
snapshot needs. `gosanja structure check` finds those as well, and it also finds a use whose import
looks allowed, because it knows where the used definition is declared. It costs 2 to 18 seconds for
each check on these projects, nearly all of it indexing. The others take less than one second, and
go-arch-lint with `deepScan` 2.4. One snapshot does not see code of other platforms.

Local trial on 2026-12-31, Linux/amd64, AMD Ryzen 7 9850X3D, Go 1.27.3, rustc 1.99.1, Node 26.14.0.

| Tool | Version | Reads |
| --- | --- | --- |
| https://github.com/iMUngHee/gosanja | 0.10.0 | a snapshot of compiler facts |
| https://github.com/sverweij/dependency-cruiser | 18.9.1 | TypeScript imports |
| https://github.com/javierbrea/eslint-plugin-boundaries | 7.4.5, ESLint 10.17.0 | TypeScript imports |
| https://github.com/fe3dback/go-arch-lint | 1.19.3 | Go imports, optionally calls (`deepScan`) |
| https://github.com/OpenPeeDeeP/depguard | 2.3.0 | Go imports |
| https://github.com/DataDog/cargo-pup | 0.1.9, nightly-2026-01-22 | `use` declarations in rustc's HIR |

## Input

The projects are https://github.com/honojs/hono at 62afa2ad9d61, https://github.com/restic/restic at
9c88ff768f10 and https://github.com/BurntSushi/ripgrep at 669cb4c755db. For each one a rule set allows
the directions that the project has. The rule sets of the other tools say the same for the modules
that the edits touch, and leave test files out. Every tool passes on the unchanged project, except
go-arch-lint with `deepScan`. That reports 82 places in restic as it is, and so fails on every edit.

Each edit was made in a fresh copy, and its answer was written down before any tool ran:

- **Named** (21). The source of the violating file names the forbidden file or package: a plain, a
  type-only, a dynamic, a side-effect or an `import()` type import, `export *`, a new file, a moved
  file; an alias, a dot or a blank import, a subpackage, a file for Windows; `use`, a full path, a
  `super` path, a glob, a grouped `use` with a new name, an item with `#[cfg(windows)]`.
- **Indirect** (6). The used definition is in the forbidden module and the path written at the use
  is an allowed one: a re-export, a type alias, a method of a returned value, a macro.
- **New place** (3). A new file or package belongs to no declared module.
- **Quiet** (15). Nothing forbidden happens: the forbidden name in a comment and a string, a local
  name like it, an allowed import, a changed body, a new test that uses the forbidden module.

## Commands

```sh
gosanja index --root . --out <snapshot> --without-structure-report --without-sources --layers base,syntax,build
gosanja structure check <snapshot> --config <policy>
gosanja structure review <snapshot> --config <policy> --brief
depcruise --config depcruise.cjs --output-type err-long src
eslint --quiet -c eslint.config.mjs src
go-arch-lint check --project-path . --arch-file go-arch-lint.yml
depguard ./internal/repository/... ./internal/fileio/...
cargo +nightly-2026-01-22 pup check --ignore-rust-version
```

## Result

An edit counts as found when the tool fails and names the file.

| Project | Tool | Named | Indirect | New place | False alarms | Time |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| hono | gosanja | 8 of 8 | 2 of 2 | 0 of 1 | 0 of 5 | 11.1 s |
| hono | dependency-cruiser | 8 of 8 | 0 of 2 | 1 of 1 | 0 of 5 | 0.5 s |
| hono | eslint-plugin-boundaries | 8 of 8 | 0 of 2 | 1 of 1 | 0 of 5 | 0.7 s |
| restic | gosanja | 6 of 7 | 1 of 2 | 0 of 1 | 0 of 5 | 2.1 s |
| restic | go-arch-lint | 7 of 7 | 0 of 2 | 1 of 1 | 0 of 5 | 0.1 s |
| restic | go-arch-lint, `deepScan` | 7 of 7 | 0 of 2 | 1 of 1 | 5 of 5 | 2.4 s |
| restic | depguard | 6 of 7 | 0 of 2 | 0 of 1 | 0 of 5 | 0.1 s |
| ripgrep | gosanja | 5 of 6 | 1 of 2 | 0 of 1 | 0 of 5 | 17.7 s |
| ripgrep | cargo-pup | 3 of 6 | 0 of 2 | 0 of 1 | 0 of 5 | 0.3 s |

The time is the median of five runs on the unchanged project, for gosanja `index` and `structure
check` together. The check alone took 0.2 to 0.4 seconds. Other programs ran on the machine
meanwhile, with a load average of 5 to 11 on 16 threads. The other tools had what an earlier run
leaves behind, and depguard and cargo-pup then have nothing to compile. On the edited copies, on a
busier machine, their medians were 1.1 and 0.4 seconds. gosanja indexes anew each time, and a Rust
snapshot starts with `cargo check`.

## Setting the rules up

| | Lines written by hand |
| --- | ---: |
| hono | gosanja 86, eslint-plugin-boundaries 22, dependency-cruiser 11 |
| restic | gosanja 231, go-arch-lint 118, depguard 61 for two packages |
| ripgrep | gosanja 58, cargo-pup 26 for two modules |

gosanja's policies list every module with its paths and every allowed direction on lines of their
own, so they are the longest. `gosanja structure draft`, new in 0.11.0, writes such a
policy from the snapshot. With the drafts for hono and restic, and for ripgrep with `crates/core`
opened, the named edits, the new places and the false alarms came out as above. The draft for restic
also failed on the type alias, because it allows only the directions that the project uses.

## What gosanja missed

- **Code of another platform.** The Windows file in restic and the `#[cfg(windows)]` item in ripgrep
  are not in a snapshot for Linux. The snapshot records that they were left out. With
  `selected-builds-only = true` the check passes, and without it the check exits 4. Snapshots of
  several builds, checked together, found the Windows file. go-arch-lint reads every file and
  found it at once.
- **A path inside a macro's body.** `$crate::flags::SearchMode` in a `macro_rules!` body, used
  through the macro in another module, gives no reference from that module.
- **An alias of a type.** The use refers to the alias, which lives in an allowed module, so nothing
  forbidden is seen there. The declaration of the alias uses the forbidden module. A policy that
  forbids that as well fails and names the file that declares the alias.
- **A file outside every module.** `structure check` lists it as a note and passes. `structure
  review` fails for it, in all three projects.

cargo-pup reads `use` declarations, so it does not see a path written in an expression or a type.

## `implements` in Go

The first policy for restic counted the relations `ref` and `implements`, and failed on the
unchanged project: `restic.BlobSet` satisfies `repackBlobSet`, a small interface that the package
`repository` declares for its own use. A Go type implements an interface without naming it, so the
lower package seems to depend on the upper one. The policy measured here counts `ref` alone, which
is the default.

## What the numbers do not say

- The edits were chosen by the people who build gosanja, to tell the kinds of evidence apart. The
  shares are no estimate of how often each kind occurs in real changes.
- The rule sets were written for this trial. Someone who knows a tool well may get more from it.
  They and the edits are described above and not published, so the trial cannot be repeated exactly.
- One edit was made at a time, on three projects that build. How the tools act on code that does not
  compile was not tried.
- cargo-modules 0.28.0 (https://github.com/regexident/cargo-modules) prints the dependencies of a
  crate and checks for cycles, but takes no rules for directions, so it is not in the table.
