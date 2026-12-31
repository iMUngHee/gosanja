# The TypeScript adapter

`gosanja-adapter-typescript` gives the engine three layers for a TypeScript or JavaScript
project:

- the base layer, an index made by `scip-typescript`;
- the syntax layer, read from the source with the TypeScript parser;
- the build layer, the configured projects and which of them includes each file.

It covers `.ts`, `.tsx`, `.mts`, `.cts`, `.js`, `.jsx`, `.mjs` and `.cjs` files, `.svelte` and
`.astro` [components](#components), and the `.json` files a project includes. It has no calls layer. A snapshot made without `--layers`,
or with `calls` among them, records the calls layer `absent` with one `missing-layer` gap; one
made with `--layers base,syntax,build` records it `not-requested`, with no gap. A call of the
syntax layer becomes a `declared` call when the base layer holds a reference on its callee's
name: the call is bound to that declaration, and nothing is claimed about what runs.

The adapter is a Node program in `adapters/typescript`. It runs the pinned and patched
`@sourcegraph/scip-typescript` 0.6.2 and the pinned TypeScript 6.0.3, both from its own
installation. The indexer and the parser use the same TypeScript release. The SCIP metadata
and snapshot manifest identify the patched indexer as `0.6.2+gosanja.23`. The patch set and
installation checks are documented in [the indexer pin](../../adapters/typescript/indexer/README.md).

## What it does to your project

The adapter takes these measures to keep itself and the tools it runs from writing in the
project, and each is tested:

- It starts with an empty environment. Its launcher clears every variable before Node starts,
  so a `NODE_OPTIONS`, a preload, a coverage or compile-cache setting or an npm setting of
  yours has no effect on it.
- The indexer gets an environment of the adapter's own: a fixed locale and time zone, and a
  home, temporary and XDG directories under `work/` in the adapter's output directory, which
  it removes when the run ends. It runs in the project's root with `--output` in that
  directory.
- It reads existing configurations and workspace manifests in place. It creates no
  configuration files and uses no package-manager commands. It never passes
  `--infer-tsconfig`, which would write a configuration file into the project.
- It reads the selected configurations and their references with the TypeScript
  configuration API before the indexer runs. It refuses a configuration that selects a
  file outside the root. Index documents keep paths relative to the analysis root.

These stay in force, outside the measures, and you should know them:

- **The tools compile your project.** scip-typescript builds a TypeScript program of every
  configured project and resolves its names with the type checker. No code of the project
  runs: there are no build scripts and no compiler plug-ins, and nothing is emitted.
- **An `extends` target outside the root is read**, as the compiler reads it, so a package
  can be indexed on its own with its repository's shared `tsconfig.base.json`.
- **Installed type declarations are read** wherever the compiler's module resolution finds
  them, `node_modules` included.

## What it needs

`node` 22.23.4 or later on `PATH`, which is scip-typescript 0.6.2's own minimum, and the
package's dependencies installed with `npm ci` in `adapters/typescript`. Then run
`node indexer/pin.ts apply` there to install the patches from npm's cache. Applying the
patches needs npm, Git and tar. The adapter selects the first configuration that applies:

1. A root `tsconfig.json`. It takes precedence over JavaScript and workspace configurations.
2. A root `jsconfig.json`. TypeScript supplies the JavaScript defaults, including
   `allowJs: true` when it is omitted. The compiler uses the config's own file selection and
   path aliases.
3. A pnpm workspace from `pnpm-workspace.yaml`, or a Yarn or npm workspace from
   `package.json` when there is no pnpm manifest. The adapter reads pnpm's `packages`
   globs, or `workspaces` as an array or an object with a `packages` array.
   An omitted pnpm `packages` field includes only the root package, as documented in
   [pnpm's workspace settings](https://pnpm.io/settings#packages).
   It considers matching package directories with a `package.json`, skipping excluded
   directories, `node_modules` and `.git`. Each member with a `tsconfig.json` or
   `jsconfig.json` is indexed in UTF-8 byte order by directory path, with `tsconfig.json`
   winning when both are present. Members with neither config and globs with no matches
   contribute no targets. A workspace with no configured members fails with `config-missing`.
   A glob can match a directory link to a package inside the root. Exclusion globs apply to
   each workspace path. For several paths to one package, the adapter uses the real directory
   path if it is matched and included, or the first included alias in UTF-8 byte order.
   Links back to the root, outside the root, or with an unresolvable target are skipped.
   Use a literal link path as the glob prefix to search inside a linked container directory.

When a project reference and another reference or selected workspace member reach the same
config file through different paths, the adapter indexes it once. It uses the physical path
if one of those paths is physical, or the first reached alias in UTF-8 byte order.

Install the project's own dependencies before indexing it. Without them the compiler cannot
resolve names into packages: a call on a value of a package's type has no reference in the
index and is an `open-call` gap, an object literal that an installed type would type becomes
property definitions of its own, and an `extends` that names a package (`"extends":
"@tsconfig/node20/tsconfig.json"`) is a `config-invalid` failure. Two snapshots of one
project are comparable only when both were made in the same install state. With the
dependencies installed the indexer also reads their declarations, which takes more time and
memory; `docs/research/typescript-adapter-measurements.md` has the figures of two projects.
The callbacks passed to top-level `test()` and `describe()` are in the module's outline, so
without the dependencies most calls in test files are `open-call` gaps.

In a source-only workspace checkout, missing package-manager links can leave imports
between workspace packages unresolved even when the adapter indexes both packages. The
base layer records `unresolved-module` gaps at those import sites, and the
module map can miss links between those packages. Prepare the workspace links before
indexing and generate any files the project's configuration requires.

This command counts gaps by kind in a snapshot at `snapshot/`.

```sh
jq -r '.gap' snapshot/gaps.jsonl | LC_ALL=C sort | uniq -c
```

Use the source ranges of `unresolved-module` rows to check which imports failed.

The analysis uses TypeScript 6.0's semantics and defaults whatever `typescript` the project
installs. A configuration option that TypeScript 6.0 does not know, such as one that only
TypeScript 7 accepts, is an error of the configuration (see below). The adapter runs on Linux
and macOS; Windows is not supported. It was developed and tested on `linux/amd64` with Node
26.12, and its tests pass there with Node 22.23.4, the minimum; macOS has not been run.

### Cost of project reference source redirects

Loading source from referenced projects can increase the CPU and memory the TypeScript
adapter uses. In a single run on the installed typescript-eslint workspace at `9049731`
with Node 26.12 on Linux, the unbuilt checkout went from 39.75 to 41.23 CPU seconds and
from 1,279 to 1,764 MiB peak RSS (38% higher). The built checkout went from 51.87 to
63.82 CPU seconds and from 1,655 to 2,846 MiB peak RSS (72% higher). These timings cover
the adapter, including the pinned indexer.

In the same unbuilt checkout, resolving cross-package imports reduced property definitions
from 106,284 to 24,600. Total entities fell from 114,033 to 32,349, close to the 32,817
entities in the built baseline.

## Using it

Install the dependencies, put a link to the launcher where the engine finds adapters (see
[adapters.md](../adapters.md)), then:

```sh
gosanja index --root <project> --out <dir>
```

The engine recognises `tsconfig.json`, `jsconfig.json` and `pnpm-workspace.yaml` as
TypeScript adapter markers. Use `gosanja index --adapter typescript --root <project> --out
<dir>` for a Yarn or npm workspace declared only by `package.json`. A root that matches
markers for multiple installed adapters also requires explicit adapter selection. From a
checkout of this repository:

```sh
npm --prefix adapters/typescript ci --ignore-scripts
(cd adapters/typescript && node indexer/pin.ts apply)
cargo build -p gosanja
mkdir -p target/ts-adapter
ln -sf "$PWD/adapters/typescript/bin/gosanja-adapter-typescript" target/ts-adapter/
export GOSANJA_ADAPTER_PATH=$PWD/target/ts-adapter
target/debug/gosanja adapter list
out=$(mktemp -d)
target/debug/gosanja index --root fixtures/ts-flow --out "$out/ts-flow"
target/debug/gosanja validate "$out/ts-flow" --root fixtures/ts-flow
```

The indexer runs once whatever layers are asked for. With `--layers base` the adapter parses
no file for syntax and writes no build facts.

## Which files it indexes

The adapter passes the selected projects and their references to scip-typescript, with
referenced projects first. Each project selects files through `files`, `include` and
`exclude`. The compiler can read files outside that selection for their types, including
imports and declarations in `node_modules`. The index contains documents for selected
files. The first project that emits a shared file supplies its document.
When configurations are reached through symbolic links, that rule also applies to
files selected under different paths to the same source.

For explicit `references` in a TypeScript configuration, the indexer enables the compiler's
source redirect. A caller can reach a referenced project's indexed source even when the
package exports a declaration file from its build directory or that declaration has yet to
be built. Set `disableSourceOfProjectReferenceRedirect` in the caller's configuration to
use ordinary module resolution. Workspace discovery selects packages for indexing.
The compiler gets its project references from the configuration, using the adapter's
selected path for each linked project.

A relative import can spell the same file another way, for example by using
`./lib/other` when the project reference uses a link `linked` to `lib`. In a project
with explicit references, the indexer uses the spelling selected by the project graph
when the import and the file resolve to the same physical file inside the root.
This also works without a package name. Configured files keep their own names,
including those indexed after the importing project.
The indexer does not choose between multiple documents for the same physical file,
or follow an alias outside the root to join symbols.

These follow from TypeScript's own rules and may surprise:

- A project referenced under two spellings, such as a directory and a link to it inside the
  root, is indexed once, under one of them.
- Once a config gives `exclude`, TypeScript no longer leaves out the `outDir` by default, so
  emitted `.js` and `.d.ts` files under an `include` such as `**/*` become documents.
- A configured file that TypeScript cannot open is neither a document nor a gap: a link to
  nothing, or, on Linux, a name with a backslash, which TypeScript reads as a separator.

## When it cannot index

Once the adapter runs, a problem with the project is reported as a failed base layer with a
code, and the engine exits 3 and names the code. What the indexer printed is passed on. When
no adapter is named and no installed adapter has a matching marker, the engine exits 2.
The checks run in the order of the table, and the first that fails decides the code.

| Code | Meaning |
| --- | --- |
| `config-missing` | no root configuration and no workspace member with a configuration |
| `config-invalid` | a selected config or workspace manifest is malformed or lies outside the root; a referenced config cannot be read as JSON or lies outside the root; a project selects a file outside the root; or a project lists files of which none exists or none the compiler loads under its options |
| `config-empty` | no project of the graph selects a file |
| `indexer-failed` | scip-typescript could not be started, was ended by a signal, or exited with a status other than 0 |
| `index-unreadable` | scip-typescript exited 0 and wrote no index |
| `index-invalid` | the index does not decode, or its metadata is missing, repeated or not that of scip-typescript 0.6.2 |
| `index-empty` | the index holds no document |
| `index-invalid-document` | a document's path is not spelled relative to the root (a `..` or `.` segment, a backslash, a drive), or its file is not in the root |
| `identity-has-path` | a symbol's package or version is a path of the machine (a rooted path, a drive, a `file:` URI or a home-relative path), which would put the machine's paths into the snapshot's keys |

A referenced config that has an error of its content, such as an unknown option, or that does
not exist, is skipped by scip-typescript with the projects it references, with only a printed
message, and the run goes on.
The adapter does the same and reports it: the base layer stays `ok` with the diagnostic
`reference-config-invalid`, which the snapshot records as a `layer-diagnostic` gap.

A type error in the project does not fail the base layer: scip-typescript indexes a program
with errors, and the references it could resolve are in the index. Run directly, the adapter
also refuses an invocation that is itself wrong (an unknown or repeated option, a layer it does
not offer, a root that is not a directory, an output directory that is missing, not empty or
inside the root): it exits 2 and writes nothing.

## What the base layer says

The adapter rewrites scip-typescript's index only to drop a document; the records it keeps are
written back byte for byte, in their order. Each document that is dropped or not whole is a
`skipped-file` gap of the base layer, and the other documents are unaffected:

| Code | Document |
| --- | --- |
| `unsupported-document` | a document of another language than TypeScript, JavaScript, JSON, Svelte and Astro, which is dropped |
| `component-transform-failed` | a component that its transformer rejects. It has no document |
| `component-mapping-ambiguous` | a component in which some generated code maps to two written places. Only what stands there is missing from its document |
| `path-unsupported` | a file whose path holds a control character, such as a tab. It is dropped |
| `source-unsupported` | a file that starts with a byte order mark or holds a carriage return not followed by a line feed, U+2028 or U+2029. TypeScript ends a line or counts a column there differently from the engine, so the index's positions would name the wrong text. It is dropped |
| `source-not-utf8` | a file that is not UTF-8. It is dropped |
| `source-too-large` | a configured file of more than 1,000,000 bytes, not counting a leading byte order mark, which scip-typescript skips |
| `configured-source-omitted` | another configured file for which scip-typescript wrote no document |

A separate base skip, `unobserved-source`, lists a source path with neither a
document nor a skip above. It can be imported or belong to a configuration
outside the selected graph. For example, `extra/only-imported.ts` in
`fixtures/ts-flow` is imported by `src/flow.ts`. Neither project lists the file.
`gosanja structure review` shows these paths without holding the check.

The adapter examines names in the package of each selected or referenced
configuration. The nearest `package.json` up to the root marks the package,
with the root as fallback. A nested package needs its own selected configuration.
The inventory covers TypeScript extensions, JavaScript where the package's
projects load it, and components of a format that a project selects. It skips links,
nonportable paths, `.git`, `node_modules`, `vendor`, `target`, `dist`, `coverage`,
`generated` and `__generated__`. It skips configured output and declaration
directories unless they contain selected inputs or lead to a selected
package. In these mixed directories the inventory ignores JavaScript and
declaration files, even handwritten ones, because they can be compiler
output. The adapter applies regular `.gitignore` files from the root down,
case-sensitively, without consulting Git's index or global settings. These
filters affect only the extra inventory. A directory or ignore file the
adapter cannot read leaves a `source-inventory-incomplete` diagnostic.

A `.json` file that a project configures is a file of the map like any other: the file and each
property name are definitions, and a reference to them ends there. The properties are numbered
as the members of an object literal are. JSON has no reference of its own and no declaration for
the syntax layer to report beyond the file. An imported `.json` file that no project configures
is an external, as an imported source file is.

A configured file that is a link leading out of the root is published as the indexer wrote it,
and the engine reports it as a `document-outside-root` gap.

**Files are named from the root.** scip-typescript names a definition by the nearest
`package.json` with a `name` above its file and the path from there. A file inside the root
with no such `package.json` up to the root is named by its path from the root, in every
project that reads it, so a call from one project into another is joined whether or not the
referenced project has a `package.json`. A `package.json` that is not valid JSON names no
package.

A file outside the root with no named `package.json` above it is an external of the package
`..`, by its file name alone, such as `` npm:..:`other.ts`/helper(). ``. The name leaves out
where the file lies, which can differ between machines.

Other readings of the index:

- **Literal members.** The indexer numbers type literals within the
  declaring file in source order. For object literal properties it counts
  occurrences of each written key separately. That lets an importing
  project resolve a member even when it sees only the second of two
  properties with the same name. Inserting an earlier literal can change
  these numbers. A property written for a declared type, as in
  `const opts = { limit: 1 } satisfies Options`, refers to that type's
  member, and a read of `opts.limit` refers to it too. A computed key written
  as `[key]` with a variable can lack a property definition even when
  the variable has a constant string value.

- **Inline types.** A type literal under a union, array or tuple keeps its
  own number under the enclosing declaration. In a type assertion or type
  argument where there is no global owner, the file owns the literal.
  Its property and method signatures can have references even when a
  local variable using the type has no symbol in the snapshot. Numeric
  keys and `unique symbol` keys are included. A read of `obj[tag]` with
  a unique symbol can refer to both the symbol and the member. A named
  intersection can still leave ambiguous members local as described below.

- **Objects written for a union.** Where the expected type is a union, a
  property in an object literal or a JSX attribute refers to the member
  of each type that has one. As in TypeScript's "go to definition", types
  that a written discriminant contradicts do not count: for
  `{ kind: "a" } | { kind: "b" }`, `kind` in `{ kind: "a" }` refers to the
  first type alone. When no type accepts what is written, all of them
  count. In an object literal, a property that none of the counted types
  declares is a definition, and so is one whose expected type is inferred
  from the literal itself.

- **Object destructuring assignments.** In `({ size } = box)`, `size` refers
  both to the property being read and to the binding being assigned.
  In `({ size: n } = box)` the reference to the property is at `size`.
  For a nested pattern with a default, the indexer looks up the key on
  both the source and the default. In `const out = ({ p: { data: n } = base } =
  { p: { data: 10 } })`, the pattern reads both `data` properties. A later
  `out.p.data` refers to the supplied property alone, even when `base` is a
  constant holding an object literal. A declared type such as an interface
  can still supply the member for both values.

  An object rest binding names no key. For a later read of the rest object,
  the indexer follows the checker. In `const base = { data: 1 }; const
  { p: { ...r } = base } = { p: { data: 2 } };`, the checker resolves
  `r.data` to `base.data`. With `{ data: 1 }` written in place of `base` in
  the pattern, it resolves the same read to the supplied `data: 2`.

  The indexer also follows elements of a `for...of`
  loop and array rest patterns. Both declarations and assignments can
  read quoted keys and computed keys with a known string or number.
  Pattern keys do not declare properties. As elsewhere, a local symbol
  can be present only in the SCIP index.

  The checker must be able to resolve the property. Inside an array rest
  pattern or a pattern with a default, an iterable without a numeric
  index type can lose a reference. For example, in `[{ size: n } = {}] = boxes`
  the indexer finds the source of `size` on `Box[]` but misses it on
  `Set<Box>`.

- **Paired accessors.** When the checker finds a getter and setter on the same
  declaration, reading `meter.value` or `meter["value"]` refers to the getter.
  Assigning `meter.value = n` refers to the setter. An update such as
  `meter.value++`, `+=` or `??=` can use both. Object bindings such as
  `const { value: local } = meter` read the getter at `value`. The name
  `local` does not read another property. A type reference or a property
  that resolves to several owners can still refer to multiple declarations.

- **Overloads and merged declarations are collision groups.** The signatures and the
  implementation of an overloaded function share one symbol, and so do the declarations of
  one interface written twice and a static and an instance member of one name in one class;
  each is a member of a collision group with its own extent, and a call to one is a call to
  the group. A function and a namespace of one name have separate symbols, and so have the
  declarations that several files add to one name, as TypeScript's library files do. At a
  direct call, tag or `new` with a bare or dotted name, the index records one declaration
  when the TypeScript checker tells which: the overload the call resolves to, or else the
  variable or class of the name when the rest are types and namespaces. A call with a type
  error that fits no overload goes to the one the checker falls back to. `String(x)` refers to
  the variable `String` and not to the interfaces of that name, and `Object.keys(x)` to one
  of the two library files' `keys`. Other references to the merged name can refer to multiple
  symbols.
- **A local value can share its name with an import.** TypeScript accepts a local value
  declared under the name of an import that brings no value, such as an interface imported
  with or without `type`, and the checker holds both as one symbol. A value read of the
  name (a call, a JSX tag, a property access, `typeof` or a shorthand property) refers to
  the local declaration, and a type position refers to the imported declaration. An
  `export default` or `export =` of the name refers to both, since it exports both meanings.
- **Intersection members.** A property or method declared in an inline type literal of a
  named variable or type alias's intersection has a symbol when the checker locates its
  declaration and its owner has a global symbol. A computed property name can use a literal
  key resolved by the checker. Parentheses around the literal or intersection are transparent.
  When several declarations contribute to the same JSX tag member, the index references
  only the declaration identified by the JSX signature. Without that evidence the tag
  member retains local occurrences. Same-name callable declarations under the same owner
  use a hash of the written signature when it distinguishes them. The hash ignores ordinary
  parameter bindings, including those in nested callback types, plus trivia and string quote
  style. It retains explicit `this`, generic type parameter names, and identifiers referenced
  within types. When the signature evidence is missing or shared, keys use a source-order
  ordinal and carry `key_stability: "positional"` in the snapshot.
- **Locals are dropped.** Functions, classes and variables declared inside a function, and
  methods of an object literal, are `local` symbols, which the engine drops. An outline can
  record calls and JSX elements that name a local closure. A parameter has a global symbol
  and no entity, so a call of one is an `open-call` gap.
- **The members of an object literal are numbered.** scip-typescript names a property of an
  object literal by its name and the number of properties of that name before it in the file
  (`id0:`, `id1:`), so an earlier property of the same name shifts it. When the syntax layer
  matches the exact indexed name token, the snapshot marks its key `positional` and uses the
  parser's name for identifiers and string literals. The base index still
  supplies the raw symbol and key. The member acquires no body or reference ownership.

## Components

A `.svelte` or `.astro` file is a file of the map when a configuration's `include` or `files`
selects it. Every token is at its place in the component, in the script and in the markup. The
indexer reads the component through the TypeScript that a pinned transformer generates, which
is `svelte2tsx` 0.7.63 for Svelte and `@astrojs/astro2tsx` 0.1.6 for Astro, and keeps a name
only where the transformer's map ties the generated text to written text of its own.
Helper names, generated types and virtual file names are left out. When one generated token
maps to two written places, neither is chosen, and the component is a `skipped-file` gap with
the code `component-mapping-ambiguous`. A component that does not transform is a gap with
the code `component-transform-failed`. An import of it still refers to its file, and nothing
is known of what it holds. If the indexer's report of these cannot be read, the base layer
keeps its index and has the diagnostic `component-report-unavailable`.

The file is the component. An import of it and a tag such as `<Card>` refer to the file, also
from a component of the other format or a `.ts` file. The attribute in `<Card title="…">` and
its shorthand refer to the prop that they set, so an Astro page refers to the props of the
Svelte components on it. Other attributes and directives define nothing. Those of an element
refer to the framework's element types when the framework is installed.

The syntax layer reads the scripts as it reads other files, with the component's positions.
It does not read the markup: each stretch of markup that holds code is an `opaque` node in the
module's outline, which the engine reports as an `opaque-region` gap. Calls in the markup are
therefore references of the base layer without a `declared` call. A component's tag carries
a `renders` row when it refers to one value. A component that only the syntax layer's parser
rejects is a `parse-failed` gap of that layer.

`docs/research/typescript-adapter-measurements.md` lists the projects on which this was
measured.

### Svelte

- Functions, types and variables at the top level of either script are definitions of the
  file, although a component does not export those of its instance script. As in a module, a
  destructured name is one when it is a `const`. When both scripts declare one name, the one
  of the instance script is named below `instance:`.
- Props are members of a type of the file, usually `Props`. An attribute and `bind:title`
  refer to them. A prop is defined in the written type, or at its name in
  `let { title } = $props()` when there is none. `export let title` is the prop itself: a read
  of `title` in the component and the attribute in another one refer to one definition.
- Snippets passed to a component define nothing.
- `$store` refers to the variable `store`. `$$props`, `$$restProps` and `$$slots` refer to
  nothing, since no source declares them.

The types of Svelte come from the project's own installation, whatever its version. Without
one, the generated code is typed with the Svelte beside `svelte2tsx`, nothing refers to that
copy, and an import of `svelte` is an `unresolved-module` gap as for any missing package.

### Astro

- What the frontmatter declares at its top level is a definition of the file, as in a module.
- Each `<script>` that Astro bundles is a module of its own. Its definitions are named below
  `script-0:`, `script-1:` and so on, in the order of the tags, so two pages can use one name.
  `<script src="./menu">` imports that file. A script with another attribute, such as
  `is:inline`, and an attribute such as `onclick="…"` are JavaScript for the browser. They are
  not read, and the syntax layer marks their code as unknown. It also marks a `src` that has no
  quotes or holds an `&`, whose file is then missing from the references. A script inside
  `<svg>` or `<template>` is read as a bundled one, although Astro leaves it in the page.
- The props are the members of the type `Props` in the frontmatter. `Astro` and `Fragment`
  refer to nothing, since no source declares them. The members of `Astro`, with `Astro.props`
  among them, have the types of the `astro` package that the project has installed. Without it
  a destructured prop does not refer to the member of `Props`.
- `astro:content` and other modules that Astro generates resolve after `astro sync` has written
  their types. Before, an import of one is an `unresolved-module` gap.
- A component with a syntax error in its frontmatter or markup does not transform.

## What the build layer reports

One target per selected or referenced configuration, with the key `tsconfig:` and the
config's path from the root, the kind `project` and the original config path as its name.
For example, the key for `packages/site/jsconfig.json` is
`tsconfig:packages/site/jsconfig.json`. Each published document lists the projects whose
configured files include it. The adapter reports file-level test marks and leaves
target-level test marks and build constraints unset.

An indexed file matching `**/*.{test,spec}.?(c|m)[jt]s?(x)` or under a `__tests__/`
directory gets `test: "file"`. These are path conventions drawn from Vitest and Jest.
Matching Playwright and Cypress specs get the same mark, and definitions inherit the mark
from their file. The adapter reads no runner configuration and runs no project code. A
custom test path can be missed, and a runner can exclude a path the adapter marks.
In-source tests (`import.meta.vitest`) and test-only helpers get no mark of their own.

A published document that no project's configured files name keeps any test mark and is a
`skipped-file` gap with the code `target-unknown`. scip-typescript indexes only configured
files, so this happens only when the two spell a path differently. A target key longer than
1,024 bytes fails the build layer with `target-key-invalid`, and the base and syntax layers
stand. When the base layer fails, the build layer fails with `base-failed`.

## What the syntax layer reports

One row for each file's module, anchored at the file's start, where the index defines the
file, and one for each declaration that the base layer defines at a single site starting at its
name: functions, classes, interfaces and their members, type aliases, enums and their members,
namespaces, the methods, constructors, accessors and properties of a class, and each variable
with a name. A constructor is anchored at its `constructor` keyword, where the index defines
it. Ordinary rows exclude parameters, type parameters, members of object or type literals,
and declarations without a name such as `export default function ()`. Numbered object
properties can have a separate identity row as described above.
A modifier such as `protected` starts the constructor body range. The name range
covers only the `constructor` keyword. The indexer gives no definition to a class member named by a number or a computed name (`42() {}`, `[Symbol.iterator]() {}`).

A row's `body` runs from the declaration's first token, its decorators included, to its last;
a variable's runs over its statement when the statement declares it alone. The engine uses it
where the index gives the definition no extent, which scip-typescript does not for accessors,
properties, namespaces and variables whose value is not a function. Its other facts are as
written:

- `visibility`: `public`, `private` or `protected` as written; otherwise `export` when the
  declaration carries `export`. `export { f }` and `export default f` give `f` none, and a
  `#private` member has none.
- `qualifiers`, in source order: `default`, `declare`, `abstract`, `static`, `async`,
  `readonly`, `override`, `accessor`, `const` (also of a `const enum`), `get`, `set`, a
  variable's `const`, `let`, `var`, `using` or `await using`, and `*` for a generator.
- `attributes`: decorators written as a name or a dotted name, without their arguments:
  `@ns.memo(1)` gives `ns.memo`. A decorator of any other form gives nothing.

A file or function block's directive prologue is its initial run of bare string-literal
expression statements. The syntax layer records every directive's text between the quotes
in `directives`, preserving order, duplicates, empty strings and escape spelling. A comment
can precede a directive. Any other statement ends the prologue. This covers `use strict`,
`use client`, `use server` and other strings. A file's directives go on its file container
and an indexed function's on its definition. Local or anonymous functions that appear in an
outline carry their directives on the corresponding `closure` node. The snapshot and diff
record these as syntax facts.

The syntax layer also reports exact import name tokens for the engine to match against
reference occurrences. This covers default, named, namespace and type-only imports, named
re-exports with a module path (including `export * as ns`), and `import x = require("m")`.
For a named alias the adapter checks both written names. In JavaScript, for object
destructuring from a bare `require("m")` with a static string, it checks the property name
(`b` in `{ b: c }`, `a` in `{ a }`) when the file declares no binding for the callee
at that point. The engine adds the `import` role only where it can attribute the indexed
reference. Type-only imports use the same role.

A `renders` row carries each opening or self-closing JSX component name's range and exact
indexed value symbol. The pinned indexer's TypeScript checker identifies the value
declaration in its compiler program. A function or constant sharing its name with a type,
including an imported one, gets the render evidence, and a class gets it through its class
symbol. Type-only references
retain their ordinary evidence. `<Group.Card>` supplies the token for `Card`, and
`<Card<T>>` supplies the token for `Card`. The adapter leaves closing tags, fragment
delimiters, namespaced tags and intrinsic names such as `div` and `foo-bar` to ordinary
base evidence. This also applies to JSX in indexed JavaScript files. Written calls such as
`React.createElement(Card)` and `jsx(Card)` keep their normal call and reference evidence.

With the automatic JSX runtime, a second reference at the opening `<` reads the factory
that TypeScript selects. An element or fragment with several children, or a spread child,
uses `jsxs`. The others use `jsx`. Development mode uses `jsxDEV` for both. The `>` of an
opening `<>` reads the runtime’s `Fragment` value. The indexer follows
the compiler's implicit import, including per-file directives and re-exports. A resolved
dependency outside the project gives an external reference. A missing module or value export,
classic JSX, preserved JSX and a `key` after a dynamic spread give no factory reference.
The outline has no call node for the factory because its name is absent from the source.

The patched indexer supplies value symbols for these JSX targets when the compiler resolves
the binding:

- `<Group.Item>`, when `Group.Item = Item` declares a property of a module-level function,
  class or `const`. The member has its own symbol. The first checker declaration defines it,
  and later assignments to that binding are write references. Branching and reassignment
  leave the member's identity with the receiver.
- `<Popover.Trigger>`, when a namespace import exposes a named value re-export. The member
  resolves to the same declaration as a named import of that export.
- A default import of a call result such as `export default memo(Card)`, `forwardRef(…)`
  or `lazy(…)`. The module defines the value at its `default` keyword.
- A module-level `const` binding such as `const [Provider, useContext] = factory()`,
  including names nested in array and object patterns. Bindings destructured from
  CommonJS `require("…")` or a property of its result follow the existing import
  resolution.

The engine needs an indexed entity or external endpoint to attach `render`. A lexical local,
a component parameter, an unresolved dynamic property and a property created only at
runtime can lack that endpoint. A static assignment that would share a symbol with a class's
instance member is left local. A write in another file can refer to a known member; it creates
a binding only if the checker records a declaration for the member.

Every function, method, constructor and accessor with a body has an outline, and so does the
value of a variable, of a class property or of an enum member. A function's outline holds its
parameters' default values, those inside a destructuring pattern included, then its body.
When a variable's value is a function, the outline is that function's, with no `closure`
around it. The module's outline is the file's top-level
code: statements, `export default` and `export =` expressions, nameless functions and classes,
and declarations without a row of their own, such as `const { a } = f()`. A class's outline is
what runs in it outside its members' rows: its `extends` expression and, each as a `closure`,
its static blocks and the members that have no row. An enum's holds the initialisers of members
without a row, and a namespace's its statements.

| TypeScript and JavaScript | Node |
| --- | --- |
| `if`, with an `else` | `branch` `if`, arms `then` and `else`; an `else if` is a `branch` inside that arm |
| `switch` | `branch` `switch`, each clause an `arm` `case` or `default` |
| `try`, `catch`, `finally` | `branch` `try`, arms `try`, `catch` and `finally` |
| `a ? b : c` | `branch` `conditional`, arms `then` and `else` |
| `&&`, `\|\|`, `??`, `&&=`, `\|\|=`, `??=` | `branch` with the operator as detail, the left operand's nodes followed by an `arm` over the right operand |
| `for`, `for … in`, `for … of`, `for await … of`, `while`, `do` | `loop` `for`, `for-in`, `for-of`, `for-await`, `while` or `do` |
| `return`, `throw`, `break`, `continue` | `exit`, the keyword as detail |
| `await`, `yield`, `yield*` | `await`, the keyword as detail |
| a function, arrow, method, accessor, constructor or class static block that has no row of its own | `closure`, with a `name` range for a direct identifier binding, a function declaration with a body, or an object literal's method or function-valued property with a non-computed name |
| a call named by an identifier or a property (`f(x)`, `x.m()`, `x?.m()`, `super.m()`), and a tagged template (`` tag`x` ``) | `call`, its callee the name |
| `new X()` where `X` declares a constructor that the index defines | `call`, its callee `X`, which the index binds to the constructor |
| `new X()` where `X` inherits a constructor declaration | `call` at `new` to the constructor selected by TypeScript. The reference at `X` still names the derived class |
| `new X()` where `X` is a class with no constructor declaration in its chain | `call` to the class at `X`, a value read |
| `super(…)` | `call` at `super` to the selected constructor, or to the named base class or constructor value (such as `Error`) when there is no constructor declaration. An anonymous class expression assigned directly to a variable can be reached through that variable when the constructor has no global symbol |
| `new X()` where `X` is a variable, property or function, such as `new Map()` | `call`, its callee `X`, which the index binds to that value |
| `new X()` or `super(…)` for a constructor the index does not define, and a call of any other expression (`make()(1)`, `fs[0]()`, `f!()`, `(f as F)()`, `(0, f)()`) | `call` without a callee, an `open-call` gap |
| a call whose callee name the index binds to two declarations, such as a method of two members of a union, one of which can be an inline type, a variable that two libraries declare (`URL` in the DOM library and `@types/node`), or a function written at the top of several script files, files without `import` or `export`, whose top-level declarations TypeScript merges into one global (under `module: node16` or `nodenext`, a `.js` file of a CommonJS package is a module even without them, and the other file's name is not found at all) | `call` without a callee, one `open-call` gap instead of two declared calls |
| a call or tagged template whose bare name binds to an unmodified local function in this outline | `call`, its `target` the binding name's range |
| another call of a local or parameter, including a method of an object literal and a local bound by destructuring (`const [get, set] = pair()`) | `call` with an `open-call` gap at the callee when it has no indexed reference: the index keeps no locals, and the adapter does not follow which function the pattern took out of the value |
| a decorator, `@memo` or `@memo(x)` | no node: a decorator is an attribute of its declaration (see `attributes`), and the references in its arguments belong to that declaration. A call in an `extends` clause, `class K extends mixin(Base)`, is a `call` of the class: it is an expression the class evaluates, where a decorator is a fact written about the declaration |
| `import(…)` | no node; what it holds is reported |
| optional chaining (`?.`) | no branch node; any call and other nodes it holds are still reported |
| a JSX element whose bare tag names an unmodified local closure in this outline | `jsx`, its `range` the whole element, `tag` the opening name token and `target` the closure's binding name |
| other JSX elements | the outline reports the syntax in attributes and children, and an indexed component may carry a `render` reference |
| a node at the 32nd level of an outline that holds more | `opaque` over its range (see below) |

The outline does not go into a nested declaration that has a row of its own. It does go into
the members of an object literal, and into the members of a class that have no row: they have
no extent of their own, so the references inside them belong to the enclosing definition, as
the outline says. Columns count UTF-16 code units, as TypeScript does, and the engine converts
them.

For a local target, the one-file TypeScript checker must bind the callee or JSX tag and a
named closure in the emitted outline to the same single declaration. Reference analysis checks for
writes to that binding. Related references that TypeScript reports as writes, such as some
shorthand object properties, also leave the target unset. Calls through properties and
aliases, declarations shared between scripts, and files using `with` or direct `eval` keep
their ordinary call treatment.
The target records the lexical binding. The outline still describes source syntax.
When a JSX wrapper would push existing syntax beyond the depth limit, only the existing
outline nodes are kept.

## What it cannot see

Each of these is a `skipped-file` gap of the syntax layer with the code named, and the other
files are unaffected:

- **A file that does not parse** (`parse-failed`) has no syntax row. TypeScript-only syntax
  in a JavaScript file, such as a type annotation, counts as not parsing.
- **An outline that would mislead** is withheld and the row keeps its other facts: one whose
  nodes fall outside the extent the index gives the definition
  (`outline-outside-definition`).

An outline is written at most 32 levels deep. A node at the 32nd level that holds more is
written as an `opaque` node over its range, which the engine reports as an `opaque-region`
gap, and the rest of the outline is kept. Each `if` is a `branch` and an `arm`, so a chain of
about sixteen `else if` reaches the limit, and what lies past it is marked unknown.

When the base layer fails, the syntax layer fails with `base-failed`. Before it writes, the
adapter checks every row against the contract's range rules (no range ends before it starts, a
node lies within its parent and follows its sibling, a callee lies within its call); a row that
breaks one is a defect of the adapter, and the syntax layer fails with `adapter-invariant`
rather than have the engine discard it, so the base and build layers stand.

A written module specifier with no resolution in the indexer's TypeScript program is an
`unresolved-module` gap of the base layer. Its range covers the literal as written,
including both quote characters of an empty specifier. This
also works when only the base layer is requested or JavaScript is indexed with `checkJs`
off. The adapter uses the resolution cache and the checker's ambient modules, so missing
type declarations for a resolved package do not make it an unresolved module. Specifiers
that a component's transformer generates and implicit imports have no gap. If the
observation cannot be read, the base layer reports `module-resolution-unavailable` and keeps
the index.

Limits that leave no gap:

- **Module paths and import names.** The module string in a static import,
  side-effect import, re-export, `require("m")` or dynamic `import("m")` remains a plain
  reference where indexed. Bare `export * from "m"` has no name token. A binding whose
  token has no global indexed reference (including some CommonJS assignments and aliases)
  has no `import` role.
- **JavaScript without `allowJs`.** When the compiler's effective `allowJs` is false, the `.js`,
  `.jsx`, `.mjs` and `.cjs` files its `include` matches are not selected: they are no documents
  and no gap, and a call from TypeScript into one is an `open-call` gap. A project that selects
  only JavaScript fails with `config-empty`.
- **CommonJS exports by assignment have no definitions.** scip-typescript defines nothing for
  `exports.f = function () {}`, `module.exports.g = () => {}` or `module.exports = class {}`,
  whose methods are locals, and a property assigned to a function (`Ctor.make = …`) is a local:
  a call of one from another file has no reference and is an `open-call` gap.
  `module.exports = { helper }` makes a call `lib.helper()` a declared call to the property
  `helper0:`, not to the function. A declaration exported by name, `class Compiler {}` then
  `module.exports = Compiler`, is resolved.
- **JSDoc types are not in the index.** Under `checkJs` too, `@typedef`, `@callback` and
  `@property` define nothing, and a type named in `@param`, `@type` or `@returns` is no
  reference, so a JavaScript project's coupling through its JSDoc types is not seen.
- **A module whose anchor is shared.** When another global is also defined at the file's start,
  the module's anchor names two definitions; it has no row, and the calls of the top-level code
  are in no outline. No such file has been seen: the adapter guards against the case.
- **A file that scip-typescript indexed only in part**, because its visitor failed on one
  file, is published as the indexer wrote it: the indexer reports this only in its log.
- **Files of one name outside the root.** Two files outside the root that no named
  `package.json` owns and that share a file name, such as `../a/index.ts` and
  `../b/index.ts`, share their symbols: references to a definition of the same name in each
  reach one external. A `package.json` with a `name` beside each keeps them apart. When the
  directories are scopes of one snapshot, such a reference stays an external and does not
  reach the other scope.
- **Vue components** are not indexed.
