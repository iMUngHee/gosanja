# TypeScript flow fixture

The project has two tsconfig projects. The root `tsconfig.json` includes `src` with
`allowJs` and references `packages/lib`, whose own `tsconfig.json` includes
`packages/lib/src`. The root `package.json` names the package `ts-flow` 0.1.0 and
`packages/lib/package.json` names `ts-flow-lib` 0.2.0, so the definitions of both projects
and the references between them use one identity per package. `src` holds TypeScript
(`shapes.ts`, `flow.ts`), TSX (`view.tsx`), JavaScript (`legacy.js`), JSX (`widget.jsx`)
and Svelte components (`Badge.svelte`, and `Broken.svelte`, which does not compile). The
import cases also use an ECMAScript test module (`imports.test.ts`), a CommonJS TypeScript
test module (`require.spec.cts`), and a CommonJS JavaScript test and its dependency
(`__tests__/imports.cjs`, `commonjs.cjs`). `extra/only-imported.ts` lies outside both
`include` lists and is reached only through an import from `flow.ts`.

Every position below was counted from the source text, not read from an index. Lines are
zero-based physical lines. A range is `[line,start,end]` on one line; `u16` columns count
UTF-16 code units, which is what the TypeScript parser and the indexer report, and `u8`
columns count UTF-8 bytes, which is what a snapshot holds. They differ after a
multibyte character, for example on `flow.ts` line 11.

## Documents and configuration

| File | Fact |
| --- | --- |
| `src/shapes.ts`, `src/flow.ts`, `src/view.tsx`, `src/widget.jsx`, `src/legacy.js` | Configured by the root project only. Each is a document. |
| `src/imports.test.ts`, `src/require.spec.cts`, `src/__tests__/imports.cjs` | Configured by the root project only. Their files and definitions have `test: "file"`. |
| `src/commonjs.cjs` | Configured by the root project only. Its file and definitions have no test mark, although the fixture's test imports it. |
| `packages/lib/src/index.ts` | Configured by `packages/lib/tsconfig.json` only. It is a document. |
| `src/Badge.svelte` | Configured by the root project through its `.svelte` extension. It is a document of the language `svelte`. `export let text` on line 1 defines the prop `Props#text` at `[1,13,17]`, and `{text}` in the markup refers to it at `[4,7,11]`. The markup `[4,0,19]` holds code that the syntax layer does not read, so it is an `opaque` node of the file and an `opaque-region` gap. |
| `src/Broken.svelte` | Configured by the root project. Its `{#if}` block is never closed, so svelte2tsx rejects it. It has no document, is absent from `files.jsonl` and has a `component-transform-failed` base skip. |
| `extra/only-imported.ts` | Configured by neither project. Its path has an `unobserved-source` base skip. It has no document and is absent from `files.jsonl`. The symbol of `onlyImported` has no definition, and the reference at `flow.ts [47,13,25]` reaches it as an external. |

Build targets are the two configs, keyed `tsconfig:tsconfig.json` and
`tsconfig:packages/lib/tsconfig.json`, each of kind `project` and named by its path. The
ten `src` documents list `tsconfig:tsconfig.json` alone, and `packages/lib/src/index.ts`
lists `tsconfig:packages/lib/tsconfig.json` alone.

`src/imports.test.ts` imports the absent `./unavailable.js` on line 13. The base layer
keeps the document and writes one `unresolved-module` gap at `[13,18,13,36]` in UTF-8.

## Import references

| File and range | Names carrying the `import` role |
| --- | --- |
| `imports.test.ts [0,7,16]` and `[0,20,25]` | default `makePlain` and named `Gauge` |
| `imports.test.ts [0,27,34]` and `[0,38,43]` | both `counter` and its alias `ticks` |
| `imports.test.ts [0,50,55]` and `[2,14,19]` | inline type `Plain` and separate type-only `Shape` |
| `imports.test.ts [1,12,18]` and `[4,12,21]` | namespace import `shapes` and namespace re-export `allShapes` |
| `imports.test.ts [3,9,14]`, `[3,16,23]` and `[3,27,32]` | named re-exports `Gauge`, `counter` and its alias `count` |
| `require.spec.cts [0,7,13]` | `shapes` in TypeScript's `import = require` |
| `__tests__/imports.cjs [0,8,14]` and `[0,16,22]` | both written property names `amount` |

The ordinary re-export of the local alias on line 6, the uses on lines 9 and 10, and the
module strings, including the bare star re-export and the dynamic import, remain plain
references. In the CommonJS destructuring, `amount` and `copied` are import aliases.
Both uses on line 2 refer to the imported property, with no separate module entity.

## Directive prologues

The file container for `src/commonjs.cjs` has `directives: ["use strict"]`. The function
`scale` in `packages/lib/src/index.ts` has `directives: ["use server"]` on its syntax row.

## Positions after an astral character

`flow.ts` line 11 is `  return count("🦀🦀") + count("ok");`. Each crab is two UTF-16
code units and four UTF-8 bytes.

| Token | u16 | u8 |
| --- | --- | --- |
| first `count` | `[11,9,14]` | `[11,9,14]` |
| second `count` | `[11,25,30]` | `[11,29,34]` |

Both are calls from `emoji` to `count`.

## Definitions and their syntax facts

The anchor of each row is its name token. A constructor's is the `constructor` keyword. A
module's row is anchored at the file's own definition, which the index places at `[0,0,0]`
whatever the file's first token is.

| File and anchor | Definition | Visibility | Qualifiers | Attributes |
| --- | --- | --- | --- | --- |
| `flow.ts [0,0,0]`, `shapes.ts [0,0,0]`, `view.tsx [0,0,0]`, `widget.jsx [0,0,0]`, `legacy.js [0,0,0]`, `index.ts [0,0,0]` | each file's module | | | |
| `flow.ts [6,16,21]` | `count` | `export` | | |
| `flow.ts [10,16,21]` | `emoji` | `export` | | |
| `flow.ts [14,13,21]` | `twiceTop` | `export` | `const` | |
| `flow.ts [16,13,18]` | `table` | `export` | `const` | |
| `flow.ts [18,9,12]` | `tag` | | | |
| `flow.ts [22,9,13]` | `make` | | | |
| `flow.ts [26,16,22]` | `source` | | `async`, `*` | |
| `flow.ts [31,22,26]` | `flow` | `export` | `async` | |
| `flow.ts [94,15,20]` | `later` | | `async` | |
| `shapes.ts [0,16,18]` | `ns`, the function | `export` | | |
| `shapes.ts [4,17,19]` | `ns`, the namespace | `export` | | |
| `shapes.ts [5,15,16]` | `ns.k` | `export` | `const` | |
| `shapes.ts [8,16,21]`, `[9,16,21]`, `[10,16,21]` | `tally`, two overload signatures and the implementation | `export` | | |
| `shapes.ts [14,17,22]`, `[18,17,22]` | `Shape`, two merged interface declarations | `export` | | |
| `shapes.ts [15,2,6]` | `Shape.area`, a method signature | | | |
| `shapes.ts [19,2,6]` | `Shape.name`, a property signature | | | |
| `shapes.ts [22,14,19]` | `BUILD` | | `declare`, `const` | |
| `shapes.ts [24,11,18]` | `counter` | `export` | `let` | |
| `shapes.ts [26,9,13]` | `memo` | | | |
| `shapes.ts [30,6,14]` | `registry` | | `const` | |
| `shapes.ts [36,22,26]` | `Base` | `export` | `abstract` | |
| `shapes.ts [37,12,17]` | `Base.level` | `protected` | | |
| `shapes.ts [39,2,13]` | `Base` constructor | | | |
| `shapes.ts [43,2,10]` | `Base.describe` | | | |
| `shapes.ts [47,11,15]` | `Base.area` | | `abstract` | |
| `shapes.ts [51,13,18]` | `Gauge` | `export` | | `registry.tag` |
| `shapes.ts [52,2,9]` | `Gauge.#secret` | | | |
| `shapes.ts [53,18,22]` | `Gauge.unit` | | `static`, `readonly` | |
| `shapes.ts [54,11,16]` | `Gauge.label` | | `accessor` | |
| `shapes.ts [55,2,6]` | `Gauge.name` | | | |
| `shapes.ts [57,2,13]` | `Gauge` constructor | | | |
| `shapes.ts [62,2,6]` | `Gauge.read` | | | `memo` |
| `shapes.ts [66,11,19]` | `Gauge.describe` | | `override` | |
| `shapes.ts [70,2,6]` | `Gauge.area` | | | |
| `shapes.ts [74,6,12]` | `Gauge.double`, the getter | | `get` | |
| `shapes.ts [78,6,12]` | `Gauge.double`, the setter | | `set` | |
| `shapes.ts [83,13,18]` | `Plain` | `export` | | |
| `shapes.ts [84,2,6]` | `Plain.size`, a class property with an initialiser | | | |
| `shapes.ts [87,24,33]` | `makePlain` | `export` | `default` | |
| `index.ts [0,16,21]` | `scale` in `packages/lib/src` | `export` | | |
| `index.ts [5,13,18]` | `Meter` in `packages/lib/src` | `export` | | |
| `index.ts [6,2,7]` | `Meter.value` | | | |
| `index.ts [8,2,13]` | `Meter` constructor | | | |
| `view.tsx [2,16,21]` | `Panel` | `export` | | |
| `view.tsx [6,16,20]` | `View` | `export` | | |
| `view.tsx [10,10,14]` | interface `Twin` | | | |
| `view.tsx [11,2,7]` | `Twin.value` | | | |
| `view.tsx [14,9,13]` | function `Twin` | | | |
| `view.tsx [18,16,24]` | `TwinView` | `export` | | |
| `widget.jsx [2,16,22]` | `Widget` | `export` | | |
| `widget.jsx [6,9,14]` | `label` | | | |
| `legacy.js [0,4,8]` | `seed` | | `var` | |
| `legacy.js [2,16,27]` | `legacyTotal` | `export` | | |

`Gauge`'s body starts at its decorator, `shapes.ts` line 50, and `Gauge.read`'s at `@memo`,
line 61. The function exported by `export default function ()` in `legacy.js` line 10 has
no name, so it has no row; it is a closure in the module's outline. Object-literal
members get no body or outline row: the property `table.first` (`flow.ts [16,23,28]`), the method
`registry.tag` (`shapes.ts` line 31) and the method `helper.run` (`flow.ts` line 80). A member of
an anonymous type literal gets none for the same reason: `children` in `Panel`'s parameter
type (`view.tsx [2,31,39]`). The arrow `registry.tag` returns, parameters and type
parameters get none either.

## Outlines

`flow` (`flow.ts` lines 31 to 92) holds, in source order:

- the `if` at line 33, whose `else` holds the `if` at line 35 with its own `else` at line 37
  (lines 33 to 39);
- a `switch` branch with a `case` arm holding a `break` exit and a `default` arm (lines 40
  to 45), whose conditional `total > 1 ? count("many") : count("few")` is a branch with
  arms `then` and `else` (line 44);
- a `try` branch with arms `try`, `catch` and `finally` (lines 46 to 52), with a `throw`
  exit in `catch`;
- loops `for` (line 53, holding an `if` with a `continue` exit), `for-in` (line 56), `for-of` (line 59),
  `for-await` (line 62), `while` (line 65) and `do` (line 68);
- a `??` branch at line 71 with the optional call `x?.read()` followed by an empty arm over
  `0`;
- closures for the arrow bound to `twice` (line 75), the local function `local` (lines 76
  to 78) and the object-literal method `helper.run` (lines 80 to 82), each holding a call
  to `count`;
- an `await` at line 89, followed by an `&&` branch at line 90 with the call to
  `mod.tally` followed by an arm that holds `await later()`;
- a `return` exit at line 91. The `if` also holds a `return` at line 34.

`source` (`flow.ts` lines 26 to 29) holds `yield` at `[27,2,7]` and `yield*` at
`[28,2,8]`. `make` holds a closure for the arrow it returns (line 23). `twiceTop`'s outline
is the arrow's own body, with no closure around it, holding the call at `[14,47,52]`.
`table`'s outline is its initialiser `{ first: count("a") }`, holding the call at
`[16,30,35]`. The index defines `first` as a global (`first0:`) with no extent.
Its identity row supplies the name `first` and a `positional` mark for the key, so the
outline of `table` still goes into the member. `registry`'s
outline (`shapes.ts` lines 30 to 34) is a closure for the object-literal method `tag` with a
closure for the arrow it returns, and no call. The class property `Plain.size` (`shapes.ts`
line 84) has the outline of its initialiser `tally("abc")`, holding the call at
`[84,9,14]`; it has no extent in the index, so its row's body decides that the call belongs
to it.
`legacyTotal` holds a `for-of` loop (line 4) and a `return` exit (line 7).

A module's outline is its top-level code outside the declarations that have rows. Every
top-level statement of `flow.ts`, `shapes.ts`, `view.tsx`, `widget.jsx` and `index.ts` is an
import or such a declaration, so their outlines are empty. `legacy.js`'s holds one closure,
the nameless default function (`[10,0]` to `[12,1]`), with a `return` exit at `[11,2,25]`
holding the call `legacyTotal([])` at `[11,9,24]`.

A class's outline is its body outside the members that have rows, and a namespace's is its
body outside the declarations that have rows. Every member of `Base`, `Gauge`, `Plain` and
`Meter` has a row, and so does `ns.k`, so these outlines are empty. `Gauge`'s decorator
`@registry.tag("gauge")` (line 50) is an attribute and gives no node, and
`extends Base implements Shape` holds no call. The interfaces `Shape` have no outline.

## Calls

Ranges are callee tokens unless marked as a whole call. All are on one line.

| Site | Written | Caller | Outcome |
| --- | --- | --- | --- |
| `flow.ts [11,9,14]`, `[11,29,34]` (u8) | `count(…)` twice | `emoji` | declared calls to `count` |
| `flow.ts [14,47,52]` | `count("t")` | `twiceTop` | declared call to `count` |
| `flow.ts [16,30,35]` | `count("a")` | `table` | declared call to `count` |
| `flow.ts [34,11,16]` | `scale(0)` | `flow` | declared call to `scale` in `packages/lib`, across the two projects |
| `flow.ts [36,12,17]` | `count("one")` | `flow` | declared call to `count` |
| `flow.ts [38,12,17]` | `tally(items.length)` | `flow` | declared call to the overloaded `tally` |
| `flow.ts [44,26,31]`, `[44,42,47]` | `count` in both conditional arms | `flow` | declared calls to `count` |
| `flow.ts [47,13,25]` | `onlyImported()` | `flow` | call to the external `onlyImported`, which has no definition |
| `flow.ts [62,27,33]` | `source()` in the `for await` head | `flow` | declared call to `source` |
| `flow.ts [71,14,18]` | `x?.read()` | `flow` | declared call to `Gauge.read` |
| `flow.ts [72,15,20]` | `new Meter(2)` | `flow` | declared call to the `Meter` constructor |
| `flow.ts [72,40,45]` | `new lib.Meter(3)` | `flow` | declared call to the `Meter` constructor |
| `flow.ts [72,61,66]` | `new Plain()`, a class without a constructor | `flow` | declared call to `Plain` and a read reference |
| `flow.ts [73,11,13]` | `ns()`, the function and namespace pair | `flow` | declared call to the function `ns` |
| `flow.ts [73,18,21]` | `` tag`x` `` | `flow` | declared call to `tag` |
| `flow.ts [74,11,22]` | `legacyTotal([1, 2])` | `flow` | declared call to `legacyTotal` in `legacy.js` |
| `flow.ts [75,31,36]`, `[77,11,16]`, `[81,13,18]` | `count` inside the three closures | `flow` | declared calls to `count` |
| `flow.ts [84,11,16]`, `[84,22,27]` | `twice(1)`, `local(2)` | `flow` | local call targets `[75,8,13]` and `[76,11,16]` in the same outline |
| `flow.ts [84,40,43]` | `helper.run(3)` | `flow` | one `open-call` gap at the member token |
| `flow.ts [85,11,15]` | `make` inside `make()(4)` | `flow` | declared call to `make` |
| `flow.ts [85,11,20]`, whole call | `make()(4)` | `flow` | `open-call` gap |
| `flow.ts [85,23,38]`, whole call | `[count][0]("e")` | `flow` | `open-call` gap; the reference to `count` at `[85,24,29]` stays a reference |
| `flow.ts [85,41,52]`, whole call | `count!("n")` | `flow` | `open-call` gap |
| `flow.ts [86,11,49]`, whole call | `(count as (t: string) => number)("as")` | `flow` | `open-call` gap |
| `flow.ts [87,11,57]`, whole call | `(count satisfies (t: string) => number)("sat")` | `flow` | `open-call` gap |
| `flow.ts [88,11,30]`, whole call | `(0, count)("comma")` | `flow` | `open-call` gap |
| `flow.ts [89,20,41]` | `import("./shapes.js")` | `flow` | no node and no gap |
| `flow.ts [90,15,20]` | `mod.tally(1)` | `flow` | declared call to the overloaded `tally` |
| `flow.ts [90,34,39]` | `later()` under `await` | `flow` | declared call to `later` |
| `shapes.ts [50,10,13]` | `registry.tag("gauge")`, `Gauge`'s decorator | `Gauge` | no node and no gap; the reference to `registry` at `[50,1,9]` belongs to `Gauge`, and `tag` is a local symbol |
| `shapes.ts [58,4,9]` | `super(level)` | `Gauge` constructor | declared call to the `Base` constructor |
| `shapes.ts [63,17,25]` | `super.describe()` | `Gauge.read` | declared call to `Base.describe` |
| `shapes.ts [75,16,20]` | `this.read()` | `Gauge.double` getter | declared call to `Gauge.read` |
| `shapes.ts [84,9,14]` | `tally("abc")` | `Plain.size` | declared call to the overloaded `tally`; none from `Plain` |
| `shapes.ts [88,13,18]` | `new Plain()` | `makePlain` | declared call to `Plain` and a read reference |
| `index.ts [9,17,22]` | `scale(start)` | `Meter` constructor | declared call to `scale` |
| `view.tsx [7,17,22]` | `count("view")` in a JSX child | `View` | declared call to `count` in `flow.ts` |
| `view.tsx [7,10,15]`, `[7,33,38]` | the `Panel` tags | `View` | references to `Panel`, no call node |
| `widget.jsx [3,17,22]` | `label()` in a JSX child | `Widget` | declared call to `label` |
| `view.tsx [7,10,15]`, `widget.jsx [3,10,15]` | opening `Panel` tags | `View`, `Widget` | references to `Panel` with the `render` role |
| `view.tsx [7,33,38]`, `widget.jsx [3,27,32]` | closing `Panel` tags | `View`, `Widget` | ordinary references to `Panel` |
| `view.tsx [19,10,14]` | self-closing `Twin` tag | `TwinView` | render reference to the function and ordinary reference to the interface |
| `view.tsx [28,20,25]`, `[28,51,56]` | paired and self-closing `Local` tags, byte columns after the crab | `LocalView` | JSX outline targets at `[23,8,13]`. The paired element retains its nested call to `count` at `[28,27,32]` |
| `view.tsx [26,26,31]`, `[27,3,10]` | shadowing `Local` alias and reassigned `Changed` | `LocalView` | neither tag links to a local closure |
| `legacy.js [11,9,20]` | `legacyTotal([])` in the nameless default function | the module `legacy.js` | declared call to `legacyTotal` |
| `__tests__/imports.cjs [0,35,42]` | `require("../commonjs.cjs")` | the module `imports.cjs` | `open-call` gap at the callee, which has no indexed reference |

The function `ns` and the namespace `ns` are two definitions with two symbols. The
reference at the callee token `[73,11,13]` uses the function's symbol. `tally`'s three sites
share one symbol, each with its own extent, and stay a collision group; so do `Shape`'s two
interface declarations. The getter and setter of `Gauge.double` have a symbol each.
