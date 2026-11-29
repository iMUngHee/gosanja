# The TypeScript adapter

`gosanja-adapter-typescript` gives the engine three layers for a TypeScript or JavaScript
project:

- the base layer, an index made by `scip-typescript`;
- the syntax layer, read from the source with the TypeScript parser;
- the build layer, the tsconfig projects and which of them configures each file.

It covers `.ts`, `.tsx`, `.mts`, `.cts`, `.js`, `.jsx`, `.mjs` and `.cjs` files. It has no
calls layer. A snapshot made without `--layers`, or with `calls` among them, records the calls
layer `absent` with one `missing-layer` gap; one made with `--layers base,syntax,build`
records it `not-requested`, with no gap. A call of the syntax layer becomes a `declared` call
when the base layer holds a reference on its callee's name: the call is bound to that
declaration, and nothing is claimed about what runs.

The adapter is a Node program in `adapters/typescript`. It runs the scip-typescript and the
TypeScript its own `package-lock.json` pins, `@sourcegraph/scip-typescript` 0.6.2 and
`typescript` 6.0.3, never a copy installed on the host or in the project. The indexer and the
parser are one TypeScript release, so their positions agree.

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
- It never passes `--infer-tsconfig`, with which scip-typescript writes a `tsconfig.json` into
  the project when there is none.
- It reads `tsconfig.json` and the projects it references with the TypeScript configuration
  API before the indexer runs, and refuses, before running it, a configuration that would make
  the indexer index a file outside the root.

These stay in force, outside the measures, and you should know them:

- **The tools compile your project.** scip-typescript builds a TypeScript program of every
  configured project and resolves its names with the type checker. No code of the project runs: there are no build
  scripts and no compiler plug-ins, and nothing is emitted.
- **An `extends` target outside the root is read**, as the compiler reads it, so a package
  can be indexed on its own with its repository's shared `tsconfig.base.json`.
- **Installed type declarations are read** wherever the compiler's module resolution finds
  them, `node_modules` included.

## What it needs

`node` 22.23.4 or later on `PATH`, which is scip-typescript 0.6.2's own minimum, and the
package's dependencies installed once with `npm ci` in `adapters/typescript`. The root must
hold a `tsconfig.json`; a project with only a `jsconfig.json`, or a package-manager workspace
without a root `tsconfig.json`, is not supported. A JavaScript project needs `allowJs`.

The analysis uses TypeScript 6.0's semantics and defaults whatever `typescript` the project
installs. A configuration option that TypeScript 6.0 does not know, such as one that only
TypeScript 7 accepts, is an error of the configuration (see below). The adapter runs on Linux
and macOS; Windows is not supported. It was developed and tested with Node 26.12 on
`linux/amd64`; macOS and the minimum Node version have not been run.

## Using it

Install the dependencies, put a link to the launcher where the engine finds adapters (see
[adapters.md](../adapters.md)), then:

```sh
gosanja index --root <project> --out <dir>
```

The engine chooses the adapter because the root has a `tsconfig.json`. A root that also has a
`Cargo.toml` or a `go.mod` is ambiguous; name the adapter with `--adapter typescript`. From a
checkout of this repository:

```sh
npm --prefix adapters/typescript ci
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

The adapter indexes what scip-typescript indexes from the root: the projects of the root
`tsconfig.json` and those it references, the referenced ones first and each once, and in each
the files its `files`, `include` and `exclude` select. A file that is only imported, or only a
type declaration in `node_modules`, is read for its types and is no document. A file two
projects configure is indexed by the first.

## When it cannot index

Once the adapter runs, a problem with the project is reported as a failed base layer with a
code, and the engine exits 3 and names the code. What the indexer printed is passed on. (When
you name no adapter and the root has no `tsconfig.json`, the adapter is never chosen: the
engine exits 2 and says that no installed adapter has a marker file there.) The checks run in
the order of the table, and the first that fails decides the code.

| Code | Meaning |
| --- | --- |
| `config-missing` | no `tsconfig.json` in the root (seen only when the adapter was named with `--adapter`) |
| `config-invalid` | the root `tsconfig.json` is not a file inside the root or has an error, such as an unknown option; a referenced config cannot be read as JSON or lies outside the root; a project selects a file outside the root; or a project lists files of which none exists or none the compiler loads under its options. The indexer would fail, or index a file outside the root, on each of these, so it is not run |
| `config-empty` | no project of the graph selects a file |
| `indexer-failed` | scip-typescript could not be started, was ended by a signal, or exited with a status other than 0 |
| `index-unreadable` | scip-typescript exited 0 and wrote no index |
| `index-invalid` | the index does not decode, or its metadata is missing, repeated or not that of scip-typescript 0.6.2 |
| `index-empty` | the index holds no document |
| `index-invalid-document` | a document's path is not a relative path the snapshot can hold, or its file cannot be read |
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
written back byte for byte, in their order. Each dropped or partly trusted document is a
`skipped-file` gap of the base layer, and the other documents are unaffected:

| Code | Document |
| --- | --- |
| `unsupported-document` | a document of another language than TypeScript and JavaScript, which is dropped: a `.json` file a project includes, or a `.svelte` component, which scip-typescript indexes through svelte2tsx and maps back to the component's positions, a mapping not checked yet |
| `source-unsupported` | a file that starts with a byte order mark or holds a carriage return not followed by a line feed, U+2028 or U+2029. TypeScript ends a line or counts a column there differently from the engine, so the index's positions would name the wrong text. It is dropped |
| `source-not-utf8` | a file that is not UTF-8. It is dropped |
| `identity-split` | a file of a referenced project with no `package.json` naming a package between the file and the project's directory. The document is kept; see below |
| `source-too-large` | a configured file of more than 1,000,000 bytes, not counting a leading byte order mark, which scip-typescript skips |
| `configured-source-omitted` | another configured file for which scip-typescript wrote no document |

A configured file that is a link leading out of the root is published as the indexer wrote it,
and the engine reports it as a `document-outside-root` gap.

**Referenced projects need a named `package.json`.** scip-typescript names a definition by the
nearest `package.json` with a `name` above its file, and stops looking at the directory of the
project being indexed. A file of a referenced project with no such `package.json` between it
and the project's directory gets a symbol relative to that directory, while the root project's
references to it use the path from the root. Its definitions, references and syntax rows agree
with one another and are kept; its cross-project references are not joined: a call into it
from the root project reaches an external, and two such files with one relative path, in two
projects, are one collision group with a `symbol-collision` gap. The fix in the project is a
`package.json` with a `name` in each referenced project's directory, as a monorepo's packages
usually have.

Other readings of the index:

- **Overloads and merged declarations are collision groups.** The signatures and the
  implementation of an overloaded function share one symbol, and so do the declarations of
  one interface written twice; each is a member of a collision group with its own extent, and
  a call to one is a call to the group. A function and a namespace of one name are two
  symbols, and a reference to the name refers to both.
- **Locals are dropped.** Functions, classes and variables declared inside a function, and
  the methods of an object literal, are `local` symbols, which the engine drops; a call of one
  of them is an `open-call` gap.
- **The members of an object literal are numbered.** scip-typescript names a property of an
  object literal by its name and the number of properties of that name before it in the file
  (`id0:`, `id1:`), so an earlier property of the same name shifts it; the adapter gives them
  no syntax row, so no reference is attributed to such a name.

## What the build layer reports

One target per tsconfig project of the graph, with the key `tsconfig:` and the config's path
from the root, the kind `project` and the config's path as its name. Each published document
lists the projects whose configured files include it. A tsconfig names no test project, so no
target or file is marked as test code, and a TypeScript file has no build constraint. A
tsconfig elsewhere in the tree that the root's graph does not reach is not a target of the
scope.

A published document that no project's configured files name has no file row and is a
`skipped-file` gap with the code `target-unknown`; scip-typescript indexes only configured
files, so this happens only when the two spell a path differently. A target key longer than
1,024 bytes fails the build layer with `target-key-invalid`, and the base and syntax layers
stand. When the base layer fails, the build layer fails with `base-failed`.

## What the syntax layer reports

One row for each declaration that the base layer defines at a single site starting at its
name: functions, classes, interfaces and their members, type aliases, enums and their members,
namespaces, the methods, constructors, accessors and properties of a class, and each variable
with a name. A constructor is anchored at its `constructor` keyword, where the index defines
it. No row is written for a parameter or type parameter, for a member of an object literal or
of a type literal, or for a declaration without a name such as `export default function ()`.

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

Every function, method, constructor and accessor with a body has an outline, and so does the
value of a variable or of a class property. A function's outline holds its parameters' default
values, then its body. When a variable's value is a function, the outline is that function's,
with no `closure` around it.

| TypeScript and JavaScript | Node |
| --- | --- |
| `if`, with an `else` | `branch` `if`, arms `then` and `else`; an `else if` is a `branch` inside that arm |
| `switch` | `branch` `switch`, each clause an `arm` `case` or `default` |
| `try`, `catch`, `finally` | `branch` `try`, arms `try`, `catch` and `finally` |
| `a ? b : c` | `branch` `conditional`, arms `then` and `else` |
| `for`, `for … in`, `for … of`, `for await … of`, `while`, `do` | `loop` `for`, `for-in`, `for-of`, `for-await`, `while` or `do` |
| `return`, `throw`, `break`, `continue` | `exit`, the keyword as detail |
| `await`, `yield`, `yield*` | `await`, the keyword as detail |
| a function, arrow, method, accessor, constructor or class static block that has no definition of its own in the index | `closure` |
| a call named by an identifier or a property (`f(x)`, `x.m()`, `x?.m()`, `super.m()`), and a tagged template (`` tag`x` ``) | `call`, its callee the name |
| `new X()` where `X` declares a constructor | `call`, its callee `X`, which the index binds to the constructor |
| `new X()` for a class without a constructor, `super(…)`, and a call of any other expression (`make()(1)`, `fs[0]()`, `f!()`, `(f as F)()`, `(0, f)()`) | `call` without a callee, an `open-call` gap |
| a call whose callee name the index binds to two declarations, such as a function and a namespace of one name | `call` without a callee, one `open-call` gap instead of two declared calls |
| a call of a local: a function, class or variable declared in a function body, a parameter, or a method of an object literal | `call`, its callee the name; the index names a local with a `local` symbol, which the engine drops, so the call is an `open-call` gap at the callee |
| a decorator, `@memo` or `@memo(x)` | no node: a decorator is an attribute of its declaration (see `attributes`), and the references in its arguments belong to that declaration |
| `import(…)`, `&&`, `\|\|`, `??` | no node; what they hold is reported |
| a JSX element | no node: whether a component is called is the runtime's business. Calls in its attributes and children are reported |

The outline does not go into a nested declaration that has a row of its own. It does go into
the members of an object literal: they have no row and no extent, so the references inside
them belong to the enclosing definition, as the outline says. Columns count UTF-16 code units,
as TypeScript does, and the engine converts them.

## What it cannot see

Each of these is a `skipped-file` gap of the syntax layer with the code named, and the other
files are unaffected:

- **A file that does not parse** (`parse-failed`) has no syntax row. TypeScript-only syntax
  in a JavaScript file, such as a type annotation, counts as not parsing.
- **An outline that would mislead** is withheld and the row keeps its other facts: one whose
  nodes fall outside the extent the index gives the definition
  (`outline-outside-definition`), and one nested more than 32 levels deep
  (`outline-too-deep`).

When the base layer fails, the syntax layer fails with `base-failed`. Before it writes, the
adapter checks every row against the contract's range rules (no range ends before it starts, a
node lies within its parent and follows its sibling, a callee lies within its call); a row that
breaks one is a defect of the adapter, and the syntax layer fails with `adapter-invariant`
rather than have the engine discard it, so the base and build layers stand.

Limits that leave no gap:

- **A file that scip-typescript indexed only in part**, because its visitor failed on one
  file, is published as the indexer wrote it: the indexer reports this only in its log.
- **A file outside the root or outside a referenced project's directory with no named
  `package.json` above it** is named by its file name alone. A reference into it, and a
  declared call on it, can then join the definition of a root-level file of the same name
  when the root has no named `package.json` either.
- **A split file's twin.** A file listed as `identity-split` can share its symbols with a file
  of another project, its twin: a root-level file of the same name in a root without a named
  `package.json`, for instance. Both kept, they are a collision group with its gap; when either
  is dropped (for a byte order mark, say), the references meant for it join the other's
  definition with no collision gap.
- **Svelte, Vue and Astro components** are not indexed.
