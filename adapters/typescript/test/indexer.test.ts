import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test, type TestContext } from "node:test";
import { SymbolRole } from "@scip-code/scip";
import { readStream } from "../src/scip.ts";
import type { Range } from "../src/syntax/positions.ts";
import { index, readJsonl, scratch, writeTree } from "./support/world.ts";

function project(t: TestContext, sources: Record<string, string>): string {
  const root = path.join(scratch(t), "root");
  writeTree(root, {
    "package.json": '{"name":"probe","version":"1.0.0"}',
    "tsconfig.json": '{"compilerOptions":{"allowJs":true,"jsx":"preserve"},"include":["src"]}',
    ...sources,
  });
  return root;
}

function occurrences(out: string, file: string) {
  const doc = readStream(fs.readFileSync(path.join(out, "index.scip"))).fields.find(
    ({ document }) => document?.relativePath === file,
  )?.document;
  assert.ok(doc, file);
  return doc.occurrences;
}

test("inserting a lexical local leaves the type literal member symbol unchanged", (t) => {
  const type = "export type Result = { readonly item: number };\n";
  const file = "src/result.ts";
  for (const local of ["", "export function read() { const x = 1; return x; }\n"]) {
    const run = index(t, project(t, { [file]: local + type }), "base");
    assert.equal(run.result.layers.base?.status, "ok", run.stderr);
    const member = occurrences(run.out, file).filter(
      ({ symbol, symbolRoles }) =>
        symbol.includes("typeLiteral") && (symbolRoles & SymbolRole.Definition) !== 0,
    );
    assert.deepEqual(
      member.map(({ symbol }) => symbol),
      ["scip-typescript npm probe 1.0.0 src/`result.ts`/Result#typeLiteral0:item."],
    );
  }
});

function renders(out: string, file: string) {
  return readJsonl(path.join(out, "syntax.jsonl")).find(
    (row) => row.row === "renders" && row.file === file,
  )?.sites;
}

test("checker-declared compound members have one binding, and class instances keep their own", (t) => {
  const compound = "src/compound.tsx";
  const statics = "src/static.js";
  const view = "src/view.tsx";
  const root = project(t, {
    [compound]: `export function Item() { return null; }
export function Group() { return null; }
Group.Item = Item;
Group.Item = () => null;
if (Date.now()) Group.Branch = Item;
else Group.Branch = () => null;
Group.Conditional = Date.now() ? Item : () => null;
export const Arrow = () => null;
Arrow.Item = Item;
`,
    [statics]: `import { Item } from "./compound.js";
export class Collision {
  Item = Item;
}
Collision.Item = Item;
export class Static {}
Static.Item = Item;
`,
    [view]: `import { Group, Arrow, Item } from "./compound.js";
import { Static, Collision } from "./static.js";
Group.Item = Item;
Group.CrossOnly = Item;
const instance = new Collision();
export const View = () => <><Group.Item /><Group.Branch /><Group.Conditional /><Arrow.Item /><Static.Item /><Collision.Item /><instance.Item /><Group.CrossOnly /></>;
`,
  });
  const run = index(t, root, "base,syntax");
  assert.equal(run.result.layers.syntax?.status, "ok", run.stderr);
  const prefix = "scip-typescript npm probe 1.0.0 src/";
  const group = prefix + "`compound.tsx`/Group().";
  const arrow = prefix + "`compound.tsx`/Arrow.";
  const class_ = prefix + "`static.js`/";
  const assigned = (file: string, symbol: string) =>
    occurrences(run.out, file)
      .filter((occurrence) => occurrence.symbol === symbol)
      .map(({ range, symbolRoles }) => [range[0], symbolRoles]);
  assert.deepEqual(assigned(compound, group + "Item."), [
    [2, SymbolRole.Definition],
    [3, SymbolRole.WriteAccess],
  ]);
  assert.deepEqual(assigned(compound, group + "Branch."), [
    [4, SymbolRole.Definition],
    [5, SymbolRole.WriteAccess],
  ]);
  assert.deepEqual(assigned(compound, group + "Conditional."), [[6, SymbolRole.Definition]]);
  assert.deepEqual(assigned(compound, arrow + "Item."), [[8, SymbolRole.Definition]]);
  assert.deepEqual(assigned(statics, class_ + "Static#Item."), [[6, SymbolRole.Definition]]);
  assert.deepEqual(assigned(statics, class_ + "Collision#Item."), [[2, SymbolRole.Definition]]);
  assert.deepEqual(assigned(view, group + "Item."), [
    [2, SymbolRole.WriteAccess],
    [5, 0],
  ]);
  assert.deepEqual(renders(run.out, view), [
    { range: [5, 35, 5, 39], symbol: group + "Item." },
    { range: [5, 49, 5, 55], symbol: group + "Branch." },
    { range: [5, 65, 5, 76], symbol: group + "Conditional." },
    { range: [5, 86, 5, 90], symbol: arrow + "Item." },
    { range: [5, 101, 5, 105], symbol: class_ + "Static#Item." },
    { range: [5, 136, 5, 140], symbol: class_ + "Collision#Item." },
  ]);
});

test("a namespace re-export and the equivalent named import refer to one value", (t) => {
  const file = "src/view.tsx";
  const root = project(t, {
    "node_modules/probe-ui/package.json":
      '{"name":"probe-ui","version":"2.0.0","types":"index.d.ts"}',
    "node_modules/probe-ui/index.d.ts":
      'export { Trigger } from "./value";\nexport type { Trigger as TypeTrigger } from "./value";\n',
    "node_modules/probe-ui/value.d.ts": "export declare function Trigger(): null;\n",
    [file]: `import * as Ui from "probe-ui";
import { Trigger } from "probe-ui";
export const View = () => <><Ui.Trigger /><Trigger /><Ui.TypeTrigger /></>;
export const invoke = () => Ui.Trigger();
`,
  });
  const run = index(t, root, "base,syntax");
  assert.equal(run.result.layers.syntax?.status, "ok", run.stderr);
  const symbol = "scip-typescript npm probe-ui 2.0.0 `value.d.ts`/Trigger().";
  assert.deepEqual(renders(run.out, file), [
    { range: [2, 32, 2, 39], symbol },
    { range: [2, 43, 2, 50], symbol },
  ]);
  assert.ok(
    occurrences(run.out, file).some(
      (occurrence) => occurrence.symbol === symbol && occurrence.range[0] === 3,
    ),
    "the ordinary value reference uses the same target",
  );
});

test("an exported call result is the default binding through memo, forwardRef and lazy", (t) => {
  const file = "src/view.tsx";
  const root = project(t, {
    "src/memo.ts": `function memo<T>(value: T): T { return value; }
function Item() { return null; }
export default memo(Item);
`,
    "src/forward.ts": `function forwardRef<T>(value: T): T { return value; }
function Item() { return null; }
export default (forwardRef(Item));
`,
    "src/lazy.ts": `function lazy<T>(load: () => T): T { return load(); }
function Item() { return null; }
export default lazy(() => Item);
`,
    "src/named.ts": `function memo<T>(value: T): T { return value; }
const Named = memo(() => null);
export default Named;
`,
    [file]: `import Memo from "./memo.js";
import Forward from "./forward.js";
import Lazy from "./lazy.js";
import Named from "./named.js";
export const View = () => <><Memo /><Forward /><Lazy /><Named /></>;
`,
  });
  const run = index(t, root, "base,syntax");
  assert.equal(run.result.layers.syntax?.status, "ok", run.stderr);
  const prefix = "scip-typescript npm probe 1.0.0 src/";
  assert.deepEqual(renders(run.out, file), [
    { range: [4, 29, 4, 33], symbol: prefix + "`memo.ts`/default." },
    { range: [4, 37, 4, 44], symbol: prefix + "`forward.ts`/default." },
    { range: [4, 48, 4, 52], symbol: prefix + "`lazy.ts`/default." },
    { range: [4, 56, 4, 61], symbol: prefix + "`named.ts`/Named." },
  ]);
  for (const fixture of ["memo", "forward", "lazy"]) {
    const symbol = prefix + "`" + fixture + ".ts`/default.";
    const definitions = occurrences(run.out, `src/${fixture}.ts`).filter(
      (row) => row.symbol === symbol && row.symbolRoles === SymbolRole.Definition,
    );
    assert.deepEqual(
      definitions.map(({ range }) => range),
      [[2, 7, 14]],
    );
  }
});

test("module const destructuring gives each binding a global name", (t) => {
  const file = "src/view.tsx";
  const root = project(t, {
    [file]: `function setup() { return [() => null, () => 1, { Part: () => null }] as const; }
export const [Provider, useCtx, { Part: Nested }] = setup();
const { Part } = { Part: () => null };
export function View(Parameter: () => null) {
  const [Local] = setup();
  useCtx();
  return <><Provider /><Nested /><Part /><Local /><Parameter /></>;
}
`,
  });
  const run = index(t, root, "base,syntax");
  assert.equal(run.result.layers.syntax?.status, "ok", run.stderr);
  const prefix = "scip-typescript npm probe 1.0.0 src/`view.tsx`/";
  assert.deepEqual(renders(run.out, file), [
    { range: [6, 12, 6, 20], symbol: prefix + "Provider." },
    { range: [6, 24, 6, 30], symbol: prefix + "Nested." },
    { range: [6, 34, 6, 38], symbol: prefix + "Part." },
    { range: [6, 51, 6, 60], symbol: prefix + "View().(Parameter)" },
  ]);
  const bindings = occurrences(run.out, file);
  for (const [line, name] of [
    [1, "Provider"],
    [1, "useCtx"],
    [1, "Nested"],
    [2, "Part"],
  ]) {
    const definition = bindings.find(
      (row) => row.symbol === prefix + name + "." && row.symbolRoles === SymbolRole.Definition,
    );
    assert.equal(definition?.range[0], line);
  }
  assert.ok(bindings.some((row) => row.symbol === prefix + "useCtx." && row.range[0] === 5));
});

test("CommonJS destructured aliases refer to the exported property without defining a module binding", (t) => {
  const file = "src/imports.cjs";
  const use = "exports.total = direct + accessed + fromFactory;";
  const root = project(t, {
    "src/values.cjs": "module.exports = { amount: 1, group: { amount: 2 } };\n",
    [file]: `const { amount: direct } = require("./values.cjs");
const { amount: accessed } = require("./values.cjs").group;
const { amount: indexed } = require("./values.cjs")["group"];
const { amount: fromFactory } = (() => ({ amount: 3 }))();
${use}
`,
  });
  const run = index(t, root, "base");
  assert.equal(run.result.layers.base?.status, "ok", run.stderr);
  const prefix = "scip-typescript npm probe 1.0.0 src/";
  const bindings = occurrences(run.out, file);
  const binding = (name: string) => prefix + "`imports.cjs`/" + name + ".";
  const candidates = new Set(["direct", "accessed", "indexed", "fromFactory"].map(binding));
  assert.deepEqual(
    bindings
      .filter(
        ({ symbol, symbolRoles }) =>
          (symbolRoles & SymbolRole.Definition) !== 0 && candidates.has(symbol),
      )
      .map(({ symbol }) => symbol),
    [binding("fromFactory")],
  );
  const imported = bindings
    .filter(({ range, symbol }) => range[0] === 4 && symbol.startsWith(prefix + "`values.cjs`/"))
    .map(({ range, symbol }) => [use.slice(range[1], range[2]), symbol]);
  assert.deepEqual(imported, [
    ["direct", prefix + "`values.cjs`/amount0:"],
    ["accessed", prefix + "`values.cjs`/amount1:"],
  ]);
});

test("a unique property of an intersection type literal has a global value reference", (t) => {
  const file = "src/view.tsx";
  const root = project(t, {
    "node_modules/qa-command/package.json":
      '{"name":"qa-command","version":"1.0.0","types":"./index.d.ts"}',
    "node_modules/qa-command/index.d.ts": `type Callback = () => null;
declare const pkg: (() => null) &
  { Input: Callback; Shared: Callback } &
  { List: () => null; Shared: Callback };
export { pkg as Command };
export declare const Joint: typeof pkg & { Input: Callback };
`,
    [file]: `import { Command as Primitive, Joint } from "qa-command";
export const View = () => <>
  <Joint.Input />
  <Primitive.Input />
  <Primitive.List />
  <Primitive.Shared />
</>;
`,
  });
  const run = index(t, root, "base,syntax");
  assert.equal(run.result.layers.syntax?.status, "ok", run.stderr);
  const prefix = "scip-typescript npm qa-command 1.0.0 `index.d.ts`/pkg.";
  const uses = occurrences(run.out, file);
  for (const [line, col, end] of [
    [2, 9, 14],
    [5, 13, 19],
  ]) {
    const references = uses.filter(
      ({ range }) =>
        range.length === 3 && range[0] === line && range[1] === col && range[2] === end,
    );
    assert.equal(references.length, 2);
    assert.ok(references.every(({ symbol }) => symbol.startsWith("local ")));
  }
  assert.deepEqual(renders(run.out, file), [
    { range: [3, 13, 3, 18], symbol: prefix + "Input." },
    { range: [4, 13, 4, 17], symbol: prefix + "List." },
  ]);
});

test("parenthesized intersection properties and selected overloads have global references", (t) => {
  const file = "src/view.tsx";
  const root = project(t, {
    [file]: `type Operand = (() => null) & (({ Input: () => null }));
declare const Whole: (((() => null) & { Input: () => null }));
type Method = ((() => null) & ({ Input(): null }));
type Mixed = (() => null) & ({ Input(): null }) & ({ Input: () => null });
type Overloaded = (() => null) & ({ Input(value: number): null; Input(): null });
type Twin = (() => null) & { Input: (value: number) => null } & { Input: () => null };
declare const Operand: Operand, Method: Method, Mixed: Mixed, Overloaded: Overloaded, Twin: Twin;
export const View = () => <>
  <Operand.Input />
  <Whole.Input />
  <Method.Input />
  <Mixed.Input />
  <Overloaded.Input />
  <Twin.Input />
</>;
`,
  });
  const run = index(t, root, "base,syntax");
  assert.equal(run.result.layers.syntax?.status, "ok", run.stderr);
  const prefix = "scip-typescript npm probe 1.0.0 src/`view.tsx`/";
  const definitions = occurrences(run.out, file)
    .filter(({ symbolRoles }) => (symbolRoles & SymbolRole.Definition) !== 0)
    .map(({ symbol }) => symbol);
  const overload = definitions
    .filter((symbol) => symbol.startsWith(prefix + "Overloaded#Input(signature"))
    .at(-1);
  const twin = definitions
    .filter((symbol) => symbol.startsWith(prefix + "Twin#signature") && symbol.endsWith(":Input."))
    .at(-1);
  assert.ok(overload && twin);
  assert.deepEqual(renders(run.out, file), [
    { range: [8, 11, 8, 16], symbol: prefix + "Operand#Input." },
    { range: [9, 9, 9, 14], symbol: prefix + "Whole.Input." },
    { range: [10, 10, 10, 15], symbol: prefix + "Method#Input()." },
    { range: [11, 9, 11, 14], symbol: prefix + "Mixed#Input()." },
    { range: [12, 14, 12, 19], symbol: overload },
    { range: [13, 8, 13, 13], symbol: twin },
  ]);
});

test("intersection JSX targets the selected declaration and supports computed literal names", (t) => {
  const file = "src/view.tsx";
  const root = project(t, {
    [file]: `interface Other { Input(value: number): null; }
type Mixed = Other & { Input(): null };
interface Favoured { Input(): null; }
type MixedReverse = { Input(value: number): null } & Favoured;
type Component = () => null;
interface Unknown { Input: Component; }
type Ambiguous = Unknown & { Input: Component };
const key = "Input";
type Literal = (() => null) & { ["Input"]: () => null };
type Constant = (() => null) & { [key](): null };
declare const Mixed: Mixed, Reverse: MixedReverse, Ambiguous: Ambiguous, Literal: Literal, Constant: Constant;
export const View = () => <>
  <Mixed.Input></Mixed.Input>
  <Reverse.Input />
  <Ambiguous.Input />
  <Literal.Input />
  <Constant.Input />
</>;
interface Shape { field: { value: number } }
type Data = Shape & { field: { value: number } };
type Callable = Other & { Input: { (): null } };
declare const Callable: Callable;
export const secondary = <Callable.Input />;
`,
  });
  const run = index(t, root, "base,syntax");
  assert.equal(run.result.layers.syntax?.status, "ok", run.stderr);
  const prefix = "scip-typescript npm probe 1.0.0 src/`view.tsx`/";
  const sites = [
    { range: [12, 9, 12, 14], symbol: prefix + "Mixed#Input()." },
    { range: [13, 11, 13, 16], symbol: prefix + "Favoured#Input()." },
    { range: [15, 11, 15, 16], symbol: prefix + "Literal#Input." },
    { range: [16, 12, 16, 17], symbol: prefix + "Constant#Input()." },
    { range: [22, 35, 22, 40], symbol: prefix + "Callable#Input." },
  ] satisfies { range: Range; symbol: string }[];
  assert.deepEqual(renders(run.out, file), sites);
  const uses = occurrences(run.out, file);
  const symbolsAt = (line: number, col: number, end: number) =>
    uses
      .filter(
        ({ range }) =>
          range.length === 3 && range[0] === line && range[1] === col && range[2] === end,
      )
      .map(({ symbol }) => symbol);
  for (const {
    range: [line, col, , end],
    symbol,
  } of sites) {
    assert.deepEqual(symbolsAt(line, col, end), [symbol]);
  }
  assert.deepEqual(symbolsAt(12, 23, 28), [prefix + "Mixed#Input()."]);
  const ambiguous = symbolsAt(14, 13, 18);
  assert.equal(ambiguous.length, 2);
  assert.ok(ambiguous.every((symbol) => symbol.startsWith("local ")));
  assert.match(symbolsAt(19, 22, 27)[0] ?? "", /^local /);
  for (const symbol of [prefix + "Literal#Input.", prefix + "Constant#Input()."]) {
    assert.ok(
      uses.some(
        (occurrence) =>
          occurrence.symbol === symbol && occurrence.symbolRoles === SymbolRole.Definition,
      ),
    );
  }
});

test("a value read of an import merged with a local value refers to the local declaration", (t) => {
  const root = project(t, {
    "src/types.ts": "export interface Option { label: string }\n",
    "src/tag.tsx": `import type { Option } from "./types";
export const View = (props: Option) => <Option label={props.label}></Option>;
const Option = (props: Option) => null;
`,
    "src/sub.tsx": `import type { Option } from "./types";
const Option = { Sub: (props: Option) => null };
export const view = <Option.Sub label="s" />;
`,
    "src/call.ts": `import { type Option } from "./types";
const Option = (label: string): Option => ({ label });
export const made = Option("c");
export const bag = { Option };
export type Shape = typeof Option;
`,
    "src/value.ts": `import { Option } from "./types";
const Option = { make: (label: string): Option => ({ label }) };
export const made = Option.make("m");
`,
    "src/default.ts": `import { type Option } from "./types";
const Option = (props: Option) => null;
export default Option;
`,
  });
  const run = index(t, root, "base,syntax");
  assert.equal(run.result.layers.syntax?.status, "ok", run.stderr);
  const prefix = "scip-typescript npm probe 1.0.0 src/";
  const imported = prefix + "`types.ts`/Option#";
  // Every use of either Option, as [line, column, symbol], definitions excluded.
  const uses = (file: string) => {
    const local = `${prefix}\`${path.basename(file)}\`/Option.`;
    return occurrences(run.out, file)
      .filter(
        ({ symbol, symbolRoles }) =>
          (symbol === local || symbol === imported) && (symbolRoles & SymbolRole.Definition) === 0,
      )
      .map(({ range, symbol }) => [range[0], range[1], symbol === local ? "local" : "imported"]);
  };
  assert.deepEqual(uses("src/tag.tsx"), [
    [0, 14, "imported"],
    [1, 28, "imported"],
    [1, 40, "local"],
    [1, 69, "local"],
    [2, 23, "imported"],
  ]);
  assert.deepEqual(uses("src/sub.tsx"), [
    [0, 14, "imported"],
    [1, 30, "imported"],
    [2, 21, "local"],
  ]);
  assert.deepEqual(uses("src/call.ts"), [
    [0, 14, "imported"],
    [1, 32, "imported"],
    [2, 20, "local"],
    [3, 21, "local"],
    [4, 27, "local"],
  ]);
  assert.deepEqual(uses("src/value.ts"), [
    [0, 9, "imported"],
    [1, 40, "imported"],
    [2, 20, "local"],
  ]);
  // A default export exports both meanings of the merged name.
  assert.deepEqual(uses("src/default.ts"), [
    [0, 14, "imported"],
    [1, 23, "imported"],
    [2, 15, "local"],
    [2, 15, "imported"],
  ]);

  assert.deepEqual(renders(run.out, "src/tag.tsx"), [
    { range: [1, 40, 1, 46], symbol: prefix + "`tag.tsx`/Option." },
  ]);
  const sub = occurrences(run.out, "src/sub.tsx").find(
    ({ range, symbolRoles }) =>
      range[0] === 1 && range[1] === 17 && (symbolRoles & SymbolRole.Definition) !== 0,
  )?.symbol;
  assert.ok(sub !== undefined && !sub.startsWith("local "), sub);
  assert.deepEqual(renders(run.out, "src/sub.tsx"), [{ range: [2, 28, 2, 31], symbol: sub }]);
});
