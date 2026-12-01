import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test, type TestContext } from "node:test";
import { SymbolRole } from "@scip-code/scip";
import { readStream } from "../src/scip.ts";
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
