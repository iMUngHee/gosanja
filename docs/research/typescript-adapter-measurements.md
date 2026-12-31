# TypeScript adapter measurements

Local observations on 2026-11-25 and 2026-11-30, Linux x86_64, Node 26.12.0, 26.13.1 and
22.23.4, npm 11.20.0. The adapter pins `@sourcegraph/scip-typescript` 0.6.2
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
  older Node. With Node 22.23.4, the official `linux-x64` tarball checked against its
  `SHASUMS256.txt`, the adapter's tests pass and `fixtures/regenerate.sh --out <dir> ts-basic
  ts-flow` gives indexes and a snapshot equal byte for byte to the checked-in ones.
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
| `svelte` | 5.59.2 | MIT | run, scip-typescript's and the adapter's |
| `svelte2tsx` | 0.7.63 | MIT | run, scip-typescript's and the adapter's |
| `@astrojs/astro2tsx` | 0.1.6 | MIT | run |
| `@emnapi/core` 2.0.0-beta.3, `@emnapi/runtime` 2.0.0-beta.3, `@emnapi/wasi-threads` 2.2.0, `@napi-rs/wasm-runtime` 1.2.7, `@tybys/wasm-util` 0.10.5 | | MIT | run, astro2tsx's |
| `tslib` | 2.9.1 | 0BSD | run, astro2tsx's |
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
  defines: every document of the scope was split. A file outside the project's directory with
  no named `package.json` above it is named by its file name alone, in the package `.` that
  the root's own files have, so a reference to `../shared/other.ts` was a reference to the
  root's `other.ts`. The adapter's patch `12-file-identity-root.patch` names every file of a
  run from one root and puts a file outside it in the package `..`;
  `adapters/typescript/test/file-identity.test.ts` holds these layouts.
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
exit 0. The snapshot was made again after the last change to the syntax layer, which gave the
module, classes, enums and namespaces outlines; the timed runs predate it, and the base layer
did not change:

| Fact | Count |
| --- | --- |
| documents published (`files`) | 1,425 |
| base skips | 18 `unsupported-document`, the `.json` files; no other skip |
| entities, externals | 114,828, 450 |
| syntax rows sent and joined | 8,669 and 8,669, of which 1,425 the files' modules |
| relations, of which `call` | 31,073, 4,328 with 8,187 sites |
| `open-call` gaps | 18,213 |
| `symbol-collision` gaps | 25 |
| targets, build file rows | 56, 1,425 |
| `dropped_local_references` | 57,323 |
| layers | base, syntax and build `present`, calls `absent` |

Every call, `new` and tagged template the TypeScript parser finds in the 1,425 published files,
26,400 of them, is a `call` node of some row's outline at its exact range. (Before the module and
the class rows had outlines, 17,509 were in none: 12,034 in top-level statements, most of them
tests, and 5,316 in `export default` expressions, such as every rule of the ESLint plugin,
`export default createRule({ … })`.) The `open-call` gaps, classified from the index:

| Count | What the call is |
| --- | --- |
| 13,153 | a callee name with no reference in the index: methods of values whose type comes from an uninstalled package, and globals of uninstalled type packages (`describe`, `it`, `expect`, `require`) |
| 3,735 | a callee that is a `local` symbol |
| 693 | `new X()` for a class without a declared constructor (`Map`, `URL`, `Error`) |
| 226 | a callee the index binds to several symbols, mostly names TypeScript's library files declare more than once (`Object.keys`, `Boolean(x)`) |
| 223 | a call of a call's result (`describe.for(x)(…)`) |
| 54 | `super(…)` |
| 41 | a callee that is a parameter |
| 35 | a parenthesised function called at once |
| 35 | `new a.B()` for a class without a declared constructor |
| 18 | other forms (element access, `new this()`) |

Most of the gaps come from measuring without the project's dependencies.

## Install state

Local measurement, 2026-11-30, Linux x86_64, Node 26.12.0 for the engine and the adapter, all
layers, one run each. Each project was copied without `.git` and indexed once without its
dependencies and once with them installed, in a scratch copy with `env -i` and the home and
package cache in scratch:

- nest (https://github.com/nestjs/nest, MIT) at commit `50e2c192`, installed with
  `npm ci --ignore-scripts --no-audit --no-fund --legacy-peer-deps` (npm 11.20.0; plain
  `npm ci` stops with ERESOLVE on a peer dependency), 1,552 packages.
- trpc (https://github.com/trpc/trpc, MIT) at commit `07180f3a`, installed with
  `pnpm install --frozen-lockfile --ignore-scripts`, pnpm 12.4.1 as its `packageManager`
  field names, through Corepack on Node 22.23.4.

| | nest, no deps | nest, deps | trpc, no deps | trpc, deps |
| --- | --- | --- | --- | --- |
| files | 1,200 | 1,200 | 1,096 | 1,096 |
| entities | 14,781 | 13,939 | 23,273 | 20,763 |
| externals | 474 | 1,404 | 573 | 3,194 |
| relations | 40,829 | 60,788 | 53,953 | 82,344 |
| of which `call` | 6,281 | 9,229 | 8,216 | 13,260 |
| syntax rows | 10,245 | 10,245 | 8,151 | 8,151 |
| `open-call` gaps | 6,257 | 2,766 | 28,519 | 7,445 |
| wall time | 9.9 s | 13.8 s | 17.7 s | 30.7 s |
| peak resident memory | 479 MiB | 771 MiB | 758 MiB | 2,416 MiB |

Wall time moves by several seconds between single runs. The tree outside `node_modules` was
unchanged after each run.

The keys differ with the install state. In nest, 1,856 entity keys are only in the snapshot
without the dependencies and 1,014 only in the one with them; in trpc, 3,217 and 707. Of these,
1,008 in nest and 707 in trpc on each side are type-literal names whose per-file counter shifts
(`typeLiteral73:` becomes `typeLiteral72:`). The rest, 848 in nest and 2,510 in trpc, are
object-literal properties that are definitions only while no installed type types their
literal; 6 keys of nest are only in the snapshot with the dependencies.

In trpc, most `open-call` gaps are in the callbacks passed to top-level `test()` and
`describe()`, which are in the module's outline: with the dependencies, 3,538 of the 3,655 gaps
that the module and class outlines added are in `packages/*/test` files, calls of locals and of
names such as `new FormData()` and `new Date(0)`, whose constructors the library declares as a
variable.

In trpc, `packages/server/src/vendor/cookie-es/set-cookie/split.ts` is a licence comment, one
`export function` and no final newline: the module's extent and the function's are both
`[17,0,90,3]`, and the engine reports them as `overlapping-bodies` with 26
`unattributed-references`, in both install states.

## JavaScript projects

Local measurement, 2026-11-30, Linux x86_64 with 16 hardware threads, Node 26.12.0, the adapter
with all its layers, on depth-1 clones copied without `.git`, with their dependencies:

- webpack (https://github.com/webpack/webpack, MIT) at commit
  `08c3407aaad9640f3fce0dbf3016b64183211749`. Its `tsconfig.json` sets `allowJs`, `checkJs`,
  `module: commonjs` and an `include` list. Installed with
  `npx yarn@1.22.22 install --frozen-lockfile --ignore-scripts`, its lock.
- prettier (https://github.com/prettier/prettier, MIT) at commit
  `ecd7fc5529548a6f9df4f82dce9c023d8b696fd0`. Its `tsconfig.json` sets `allowJs`, `checkJs`,
  `module: NodeNext` and a long `exclude`. Installed with
  `npm install --ignore-scripts --legacy-peer-deps` after removing `.yarnrc.yml`, whose yarn 4
  runs a plug-in of the repository: versions resolved on the day, not its lock.

| | webpack | prettier |
| --- | --- | --- |
| documents published | 996 | 570 |
| base skips | 43 `unsupported-document` (JSON schemas), 1 `source-too-large` | none |
| calls the parser finds, and in some row's outline | 77,010 and 76,994 | 8,183 and 8,183 |
| `opaque-region` gaps | 2 | 0 |
| `open-call` gaps | 15,796 | 2,157 |
| `symbol-collision` gaps | 64 | 4 |
| the adapter alone, three runs, before the outline limit was cut with `opaque` nodes and parameters were read whole | 39.0, 38.2, 39.2 s; peak 2,523, 2,016, 2,517 MiB | 11.8, 11.8, 19.7 s; peak 1,560, 1,561, 1,361 MiB |

The 16 webpack calls in no outline are in `JavascriptParser#_initializeEvaluating`, below the
two `opaque` nodes where a chain of `else if` on the operator passes the outline's 32 levels.
Of webpack's 64 collisions, 4 are a static and an instance member of one name in one class
(`CssModule#deserialize()`); 60 are object-literal properties of one name in two literals that
both carry the counter 0, such as `contextModuleFactory0:` in `lib/Compiler.js`. Unverified:
why the counter does not advance there; a small reproduction did advance it. The tree outside
`node_modules` was unchanged after every run, and the three runs' syntax and build files were
equal byte for byte.

webpack's `open-call` gaps (the classes measured before the outline limit was cut with
`opaque` nodes, 15,779 then): 7,509 callees that are `local` symbols; 4,686 `new X()` without a
constructor symbol, about 3,890 of them TypeScript library classes (`Set`, `Map`, `Error`);
2,073 callees bound to several symbols, library names such as `Object.keys`; 429 parameters;
343 `super(…)`; 219 property names with no reference; and the other forms. Without the
dependencies, 11,374 callees had no reference, since without `@types/node` neither `require`
nor what it returns is typed.

Known gaps of these measurements: five projects; Node 22 ran the adapter's tests and the
fixtures, not these projects; macOS was not run.

## Source inventory dependency, 2026-12-31

The adapter pins `ignore` 7.0.17 for the rules in each package's `.gitignore`.
https://registry.npmjs.org/ignore/-/ignore-7.0.17.tgz

With Node 26.14.0, `npm install --offline --ignore-scripts --save-exact ignore@7.0.17`
added one package. Its installed `package.json` and `LICENSE-MIT` give the MIT
licence. The adapter uses the matcher on relative paths. It does not query
the Git index or read a user's global excludes.

## Svelte components, 2027-01-01

Node 26.14.0, Linux x86_64, the patched scip-typescript `0.6.2+gosanja.23` with svelte2tsx
0.7.63 and Svelte 5.59.2. Five public trees were cloned without installing anything. Their own
configurations were replaced by one `tsconfig.json` per tree, which includes every `.ts`, `.js`
and `.svelte` file and maps `$lib` to `src/lib`, as SvelteKit's generated configuration does.

| Tree | Commit |
| --- | --- |
| `web` of https://github.com/immich-app/immich | `9fb8ce76f51f` |
| https://github.com/themesberg/flowbite-svelte | `85f20a048ec5` |
| `docs` of https://github.com/huntabyte/shadcn-svelte | `664e76ca6241` |
| `apps/svelte.dev` of https://github.com/sveltejs/svelte.dev | `ca9a1e38128d` |
| `packages` of https://github.com/sveltejs/svelte.dev | `ca9a1e38128d` |

One run each of the base, syntax and build layers, with adapter 0.5.1, which dropped the
components after the indexer had read them, and with the components published. Definitions and
references are the ones at a component's own tokens, locals included. "From elsewhere" counts
the references to a component's file from other files.

| Tree | Components | Definitions | References | From elsewhere | Seconds | Peak RSS, MiB |
| --- | --- | --- | --- | --- | --- | --- |
| immich | 413 | 10,446 | 44,661 | 3,392 | 5.8 to 7.1 | 683 to 789 |
| flowbite-svelte | 1,296 | 13,891 | 45,816 | 5,022 | 5.0 to 6.5 | 685 to 831 |
| shadcn-svelte | 2,125 | 22,002 | 121,314 | 45,958 | 8.1 to 9.9 | 935 to 1,126 |
| svelte.dev, app | 514 | 2,972 | 7,966 | 415 | 2.3 to 2.9 | 408 to 448 |
| svelte.dev, packages | 43 | 833 | 3,172 | 192 | 1.6 to 1.8 | 343 to 367 |

- All 4,391 components transformed and parsed, and no generated token mapped to two written
  places.
- Every occurrence covers a whole token of the component's text on one line.
- No reference names a member of a component that the component does not define. Before the
  last patch 777 did: `$store` where the store was destructured, props of a `$props()` without
  a written type, and `$$restProps`.
- Attributes, directives and snippets passed as props are properties of generated objects.
  Without the patches the indexer defined 48,635 of them as members of the component.
- In the other files 1,238 references were lost and none was added. All 1,238 went to the Svelte
  beside svelte2tsx, which these trees do not use; their imports of `svelte` are unresolved.

The projects' own Svelte was tried on small samples: with 5.1.0 and 4.2.19 installed, references
to Svelte carry the installed version, and without one they are unresolved imports.

Known gaps: the dependencies of the five trees were not installed, `svelte-kit sync` was not
run, and no component of these trees fails to transform, so both component gap codes are
covered by the adapter's tests alone.

## Astro components, 2027-01-01

Node 26.14.0, Linux x86_64, the patched scip-typescript `0.6.2+gosanja.23` with
`@astrojs/astro2tsx` 0.1.6, which Astro publishes to "Convert .astro files to TSX for TypeScript
editor tooling" as WebAssembly (https://www.npmjs.com/package/@astrojs/astro2tsx,
https://github.com/withastro/compiler-rs). With the packages it needs it takes 4.9 MB, and none
of them has an install script. Four public trees were cloned and their locked dependencies
installed with install scripts off. Their own configurations were used.

| Tree | Commit | Astro |
| --- | --- | --- |
| https://github.com/onwidget/astrowind | `14e1a691f805` | 7.3.1 |
| https://github.com/saicaca/fuwari | `6d39b0dec412` | 5.13.10 |
| https://github.com/withastro/docs | `fbbff1e3ad41` | 7.4.2 |
| https://github.com/withastro/starlight | `e83606a0f1a3` | 7.4.4 |

Three runs each of the base and syntax layers, with adapter 0.5.1, which did not select the
components, and with them. The runs of one kind differed by at most 0.1 s, and the peak is the
median. Definitions, references and "from elsewhere" are counted as for Svelte above, for the
`.astro` files alone. fuwari also has 4 Svelte components.

| Tree | Components | Definitions | References | From elsewhere | Seconds | Peak RSS, MiB |
| --- | --- | --- | --- | --- | --- | --- |
| astrowind | 91 | 1,648 | 11,019 | 1,035 | 1.3 to 2.3 | 471 to 552 |
| fuwari | 27 | 453 | 2,937 | 125 | 1.3 to 1.7 | 473 to 521 |
| docs | 81 | 691 | 3,404 | 166 | 2.5 to 3.1 | 823 to 876 |
| starlight | 95 | 833 | 4,532 | 454 | 3.5 to 4.2 | 842 to 930 |

- All 294 components transformed and parsed, no two parts of the generated text overlapped, and
  each part that the converter calls verbatim equals the written text at its place.
- Every occurrence covers a whole token of the component's text on one line, and no reference
  names a member of a component that the component does not define.
- The components hold 47 scripts that Astro bundles, two of which name a file with `src`.
- In the other files no reference between files was lost. 120 were added, all to components
  that a `.ts` file imports.
- An attribute refers to the prop of a Svelte component with and without runes. JSX passes the
  props as the first argument and a Svelte component takes them as the second, so the indexer
  has a rule for it.

Known gaps: `astro sync` was not run, so 9 imports of `astro:content` in docs are unresolved
modules, and 27 imports of images, styles and `astro:assets` with them. No component of these
trees fails to transform or has an ambiguous place, so both gap codes are covered by the
adapter's tests alone. Vue and React components in Astro pages were not tried.
