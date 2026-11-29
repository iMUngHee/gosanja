# TypeScript adapter measurements

Local observations on 2026-11-25 and 2026-11-30, Linux x86_64, Node 26.12.0 and 26.13.1, npm
11.20.0. The adapter pins `@sourcegraph/scip-typescript` 0.6.2
(https://www.npmjs.com/package/@sourcegraph/scip-typescript/v/0.6.2, published 2026-11-10)
and `typescript` 6.0.3; every probe below used those versions, installed with
`npm install --ignore-scripts` into a scratch directory outside the repository. The probe
projects were small synthetic trees written for the purpose; where a fact is also a test of
the adapter, the test is named, and it holds the input.

## Versions and what the pin rests on

- npm's `latest` for `typescript` on 2026-11-30 is 7.0.2, the compiler rewritten in Go. Its
  package depends on one native binary package per platform
  (`@typescript/typescript-linux-x64` and seventeen more) and exports only `unstable/*`
  entry points (`npm view typescript@7.0.2 exports`). scip-typescript 0.6.2 depends on
  `typescript` `^6.0.3` and uses its in-process compiler API, so 6.0.3 is the last release
  both the indexer and the adapter's parser can share. npm lists no SCIP indexer built on
  TypeScript 7 (`npm search scip typescript`, 2026-11-30).
- scip-typescript 0.6.2's `engines` is `node >=22.23.4`; the adapter's launcher refuses an
  older Node. Only Node 26 was run.
- The pinned indexer indexes `fixtures/ts-basic`, copied to `/tmp/gosanja-fixtures/ts-basic`,
  to bytes equal to the checked-in `index.scip`, which was made with Node 26.13.1; with Node
  26.12.0, in the caller's environment and under `env -i` with a home and temporary directory
  of its own, the bytes are the same. `fixtures/regenerate.sh --out <dir> ts-basic` repeats
  this.
- The installed tree has one `typescript`, shared by scip-typescript, svelte2tsx and the
  adapter (`npm ls typescript`), and one `@bufbuild/protobuf` 2.17.0 and `@scip-code/scip`
  0.10.0.

The packages of `adapters/typescript/package-lock.json` and their licences, from the lock:

| Package | Version | Licence | Use |
| --- | --- | --- | --- |
| `@sourcegraph/scip-typescript` | 0.6.2 | Apache-2.0 | run |
| `typescript` | 6.0.3 | Apache-2.0 | run |
| `@scip-code/scip` | 0.10.0 | Apache-2.0 | run |
| `@bufbuild/protobuf` | 2.17.0 | Apache-2.0 AND BSD-3-Clause | run |
| `svelte` | 5.59.2 | MIT | run, scip-typescript's |
| `svelte2tsx` | 0.7.63 | MIT | run, scip-typescript's |
| `aria-query` 5.3.1, `axobject-query` 4.1.0 | | Apache-2.0 | run, svelte's |
| `@jridgewell/gen-mapping` 0.3.13, `remapping` 2.3.5, `resolve-uri` 3.1.3, `sourcemap-codec` 1.6.0, `trace-mapping` 0.3.31, `@sveltejs/acorn-typescript` 1.0.13, `@types/estree` 1.0.11, `acorn` 8.19.0, `clsx` 2.1.1, `commander` 15.1.0, `dedent-js` 1.0.1, `devalue` 6.0.4, `esm-env` 1.2.2, `esrap` 2.4.2, `is-reference` 3.0.3, `locate-character` 3.0.0, `magic-string` 0.30.21, `progress` 2.0.3, `scule` 1.3.0, `zimmerframe` 1.1.5 | | MIT | run, scip-typescript's and svelte's |
| `ajv` 8.20.0, `fast-deep-equal` 3.1.3, `json-schema-traverse` 1.0.0, `require-from-string` 2.0.2, `prettier` 3.10.1, `@types/node` 22.20.7, `undici-types` 6.21.0 | | MIT | dev |
| `fast-uri` | 3.1.9 | BSD-3-Clause | dev, ajv's |

Installed, the dependencies take about 31 MB, 24.3 MB of it `typescript` (`npm view <package>
dist.unpackedSize`).

## What scip-typescript writes and does

Read from the published `dist/src` of 0.6.2 (`main.js`, `ProjectIndexer.js`, `FileIndexer.js`,
`Packages.js`) and observed on probe projects:

- **Writes.** With `--infer-tsconfig` and no `tsconfig.json`, it writes one into the project,
  even with `--output` elsewhere. Without it, a configured project's tree hashes equal before
  and after a run, and the home and temporary directories it was given stay empty.
- **Project selection.** `indexSingleProject` reads `<root>/tsconfig.json` with
  `ts.readConfigFile` and `ts.parseJsonConfigFileContent` (with a `.svelte` extra file
  extension, and jsconfig defaults only when a `jsconfig.json` has `compilerOptions`), then
  indexes the referenced projects first, each once by the string it was named by. A config
  that does not parse as JSON makes `loadConfigFile` throw and the process exit 1. A config
  with any other error than TS18003 is skipped with its references and a printed message, and
  the run goes on. A project whose `fileNames` hold no file the compiler loads (all missing,
  or `.js` without `allowJs`) throws `no indexable files in project` and exits 1. Only files
  in some project's `fileNames` become documents; one reached only by an import does not.
  `{"files": [], "references": [...]}` raises no diagnostic. (`test/base.test.ts`.)
- **Size.** `--max-file-byte-size 1mb` is 1,000,000 bytes; a file whose text, without a
  leading byte order mark, is longer is skipped with an `info:` line and no document.
- **Identities.** One `Packages(projectRoot)` per project names each file by the nearest
  `package.json` with a string `name` above it, stopping at the project's directory. A
  referenced project in a subdirectory without one gives its definitions
  `npm . . <path from the project directory>`, while the root project's references to them
  use the path from the root. Input: a root with a `package.json` named `app`, a root
  `tsconfig.json` of `{"files": [], "references": [{"path": "./src"}, {"path": "./test"}]}`,
  and `src/tsconfig.json` and `test/tsconfig.json` without a `package.json` beside them;
  `src/lib.ts` got `npm . . lib.ts/` where `Packages(root)` gives `npm app 1.0.0 src/lib.ts/`,
  and the reference in `test/t.ts` was to `npm app 1.0.0 src/lib.ts/lib().`, which no document
  defines: every document of the scope was split. The tests "a referenced project without a
  named package.json is kept and listed as identity-split" and "ts-flow without the lib's
  package.json …" in `adapters/typescript/test/base.test.ts` hold smaller layouts. A file
  outside the root with no named `package.json` above it is named by its file name alone.
- **Extents.** `enclosingRange` is given for functions, enums, type aliases, classes,
  methods, interfaces, constructors, and variables whose value is a function (the whole
  statement when it declares one name); not for accessors, properties, namespaces or other
  variables. An extent starts at a decorator. Each overload signature has its own.
- **Constructors.** A reference at `X` in `new X()` is to `X#<constructor>().` when the class
  declares a constructor, and to the class otherwise; the constructor's definition is on its
  `constructor` keyword.
- **Merging.** Overload signatures and the implementation share one symbol; so do two
  declarations of one interface. A function and a namespace of one name are two symbols, and
  a call `ns()` has a reference to each on one token.
- **Locals.** Functions, classes and variables declared in a function body, and the methods
  of an object literal, are `local` symbols. The properties of an object literal are globals
  named by the property's name and the number of properties of that name before it in the file:
  `const a = { id: 1, name: "x" }; const b = { id: 2 }; function f() { const c = { id: 3 } }`
  gives `id0:`, `name0:`, `id1:` and `id2:`, the last inside a function.
- **Failures it hides.** An exception in one file's visitor is printed and the partial
  document written, with exit 0.
- **Positions.** Documents declare `UTF16CodeUnitOffsetFromLineStart`. A byte order mark
  shifts the first line's columns by one against the engine's count; a lone CR, U+2028 and
  U+2029 end a line for TypeScript and not for the engine; the indexer accepts a file that is
  not UTF-8. On LF and CRLF files the producer's and the engine's ranges slice the same text.
  (`test/base.test.ts`, the documents the adapter drops.)
- **Repeatability.** Two runs of the adapter on one tree give equal indexes and equal
  snapshots (`fixtures/regenerate.sh --out` twice on `ts-flow`).

## The parser

- `ts.createSourceFile` reports no parse diagnostics through the public API; the adapter gets
  them from a one-file program (`noLib`, `noResolve`, `types: []`, `allowJs`) with
  `getSyntacticDiagnostics`, which also reports TypeScript-only syntax in a JavaScript file
  (TS8010). A broken TypeScript file gave TS1005 three times; `let x: number = 1;` in a `.js`
  file gave TS8010.
- `getSupportedExtensions` is not in `typescript.d.ts`, so the adapter derives the extensions
  a project loads from `allowJs`, `resolveJsonModule` and the presence of a `.svelte` file.

## The adapter on a public project

Local measurement, 2026-11-30, Linux x86_64 with 16 hardware threads, Node 26.12.0. Input:
typescript-eslint (https://github.com/typescript-eslint/typescript-eslint, MIT) at commit
`904973196321a8b480ae4da7414c7dfbd2dbc9ac`, a shallow clone without `node_modules`: no
dependency of the project was installed, so references into packages resolve only where the
monorepo's own sources provide them. Its root `tsconfig.json` references 56 projects, which
configure 1,443 files (1,320 `.ts`, 55 `.tsx`, 39 `.mts`, 18 `.json`, 6 `.js`, 3 `.cts`, 2
`.mjs`).

Each of five runs copied the tree, without `.git`, to a new directory, hashed every file, ran
the installed launcher with all its layers,

```sh
env -i PATH=<node's directory>:/usr/bin:/bin \
    adapters/typescript/bin/gosanja-adapter-typescript index --root <copy> --out <new dir>
```

and hashed the tree again. Wall time and peak resident memory are those of the launcher and
the processes it waited for (`getrusage(RUSAGE_CHILDREN)` after the run, from a Python
wrapper, since the host has no `/usr/bin/time`).

| Run | Wall time | Peak RSS | Tree after |
| --- | --- | --- | --- |
| 1 | 13.05 s | 1,088 MiB | unchanged |
| 2 | 12.16 s | 1,088 MiB | unchanged |
| 3 | 10.54 s | 1,122 MiB | unchanged |
| 4 | 10.36 s | 1,089 MiB | unchanged |
| 5 | 10.38 s | 1,120 MiB | unchanged |

Median 10.54 s and 1,089 MiB. The five indexes are equal apart from their metadata, which
names the copy's directory, and the five `syntax.jsonl` and `build.jsonl` files are equal byte
for byte.

`gosanja index` with the adapter installed, then `gosanja validate`, on the first copy: both
exit 0. The snapshot (made again after the last change to the syntax layer, which added the
calls in parameters' default values; the timed runs predate it):

| Fact | Count |
| --- | --- |
| documents published (`files`) | 1,425 |
| base skips | 18 `unsupported-document`, the `.json` files; no `identity-split`, `source-unsupported`, `source-not-utf8` or omission |
| entities, externals | 114,828, 450 |
| syntax rows sent and joined | 7,244 and 7,244 |
| relations, of which `call` | 29,809, 3,064 |
| `open-call` gaps | 4,229 |
| `symbol-collision` gaps | 25 |
| targets, build file rows | 56, 1,425 |
| `dropped_local_references` | 57,323 |
| layers | base, syntax and build `present`, calls `absent` |

Known gaps of this measurement: the open calls were not classified. Unverified: that most of
them are calls of locals, which the index names with `local` symbols. One project only, without
its dependencies installed; Node 22 and macOS were not run.
