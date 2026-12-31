# Do the tests that `gosanja impact` lists include the ones that really run the code?

Mostly. On three public projects each test was run by itself and the functions that it executed
were recorded. For a function that a test executed, `gosanja impact` listed that test's file in
99.3% of the cases in Go, 95.9% in Rust and 91.0% in TypeScript. Of the files that it listed,
51% to 60% had executed the function. A search for the function's name in the test files found
12%, 69% and 17%.

Local measurements on 2026-12-31, Linux/amd64, Go 1.27.3, rustc 1.99.1, Node 26.14.0, vitest
5.1.2. The snapshots were made shortly before Gosanja 0.10.0, which brought the command, with
adapters that still carried the versions 0.3.0 (Go, TypeScript) and 0.9.0 (Rust). The command of
the 0.10.0 release finds the same shares in them.

## What was compared

| Project | Commit | Tests run | Unit | What records the execution |
| --- | --- | --- | --- | --- |
| https://github.com/restic/restic | 9c88ff768f10 | 665 of 666 | one test function | the package's test binary with `-test.run '^Name$' -test.coverprofile` |
| https://github.com/honojs/hono | 62afa2ad9d61 | 107 of 111 | one test file | V8 coverage through `vitest run <file> --coverage.enabled` |
| https://github.com/BurntSushi/ripgrep | 669cb4c755db | 968 of 981 | one test function | `-C instrument-coverage`, `llvm-profdata` and `llvm-cov export` for each test |

The tests ran without network access. A test that failed there still counts for restic and hono,
as it ran what it ran. ripgrep's failed tests are left out. One test of restic left no profile.
hono's 111 files are those under `src`: its main vitest project leaves out two of them, and two
more executed none of the functions.

An executed function was matched with the innermost definition around the position that the
coverage names. Functions in test code were left out as targets. For Go, what a package's
initialisation runs before any test was subtracted. Each remaining definition was asked about
with `gosanja impact <snapshot> <key> --all`, and the files under "Tests" were compared with the
files whose tests had executed it.

```sh
gosanja index --root <project> --out <snapshot>
gosanja impact <snapshot> <key> --all
```

## Result

A pair is one definition and one test file that executed it. For the last column, hono and ripgrep
do not count listed files whose tests were not run, and restic counts them.

| Project | Definitions | Pairs | Found | Definitions with every file found | Listed files that ran it |
| --- | ---: | ---: | ---: | ---: | ---: |
| restic | 1,512 | 22,375 | 22,209 (99.26%) | 95.4% | 50.7% |
| ripgrep | 1,422 | 3,034 | 2,911 (95.95%) | 93.3% | 60.1% |
| hono | 610 | 4,250 | 3,866 (90.96%) | 94.1% | 58.1% |

Rust's tests are often in the file that they test, which makes a pair easy. Of ripgrep's 1,964
pairs across files, 1,858 (94.60%) were found.

The same comparison for the simplest search, the test files that hold the definition's name as a
word:

| Project | Found | Listed files that ran it |
| --- | ---: | ---: |
| restic | 11.87% | 20.4% |
| ripgrep | 69.31%, across files 52.60% | 23.9% |
| hono | 16.75% | 39.9% |

For restic, the test files of the function's own package held 13.22% of the pairs.

## How long an answer is

For 150 random callable definitions outside tests, the bytes of the answer without `--all`, and
of `grep -rnw <name>` over the project's files of that language:

| Project | impact: median, 90%, largest | grep: median, 90%, largest |
| --- | --- | --- |
| restic | 1,979, 3,408, 5,052 | 1,187, 19,615, 51,882 |
| hono | 875, 2,322, 2,698 | 601, 36,426, 157,983 |
| ripgrep | 1,214, 2,146, 2,835 | 2,757, 30,600, 134,086 |

The sizes are of the last build before 0.10.0, whose answers are up to 2% longer. The median
answer is longer than that of a search in restic and hono and shorter in ripgrep. It holds the
indirect uses and the tests, which the search does not, and it stays small for common names.

## What was missed

- **Calls through a value of an open type.** 330 of hono's 384 missing pairs go through one line,
  `(this as any).buildAllMatchers()`. The snapshot records a gap there and no target.
- **Go's `error`.** `fatalError.Error` misses 17 files and `Error.Error` of restic's checker 4.
  The adapter does not record that a type implements the built-in `error`, so a call of `Error()`
  on such a value does not reach the method.
- **Tests that a macro writes.** Of ripgrep's 123 missing pairs, 73 are in
  `crates/ignore/src/types.rs`, whose tests are written by the macro `matched!`. Another 40 are in
  `crates/globset/src/glob.rs`, which has test macros of its own. Unverified: that they are the
  cause there. The operator `Index<Match>` is missing as well.
- **Methods found by reflection.** restic's `internal/backend/test` runs every method of its suite
  whose name begins with `Test`, which it finds with `reflect`. The three backend test files that
  use the suite are missing for the functions that only those methods reach.

## What the numbers do not say

- A listed file that did not execute the function is not always wrong. A branch that this run did
  not take, or another implementation behind the same interface, is a dependency too. The share
  is a measure of how many tests one would run for nothing, not of errors.
- Only functions that some test executes were asked about. Whether "No test that reaches it is
  recorded" is right for the others was not measured.
- The three projects are open source and tested well. One project for each language does not
  carry over to every other.
- Whether a person or an agent makes better changes with the answer was not tested.
- hono's unit is a file, so a test file that reaches a function through one of many tests counts
  the same as one whose every test does.
