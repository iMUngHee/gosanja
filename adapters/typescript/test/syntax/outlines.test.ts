import assert from "node:assert/strict";
import { test } from "node:test";
import { MAX_DEPTH } from "../../src/syntax/layer.ts";
import { index, schemaErrors } from "../support/world.ts";
import { project, rows, rowAt } from "./support.ts";

test("an outline deeper than the limit is cut there with an opaque node, and the rest is kept", (t) => {
  let body = "g();";
  for (let i = 0; i <= MAX_DEPTH; i++) body = `if (x) { ${body} }`;
  const root = project(t, {
    "src/deep.ts": `export function deep(x: boolean) { g(); ${body} }\nfunction g() {}\n`,
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const outline = rowAt(indexed.out, 0, 16)!.outline as {
    k: string;
    range: number[];
    children?: unknown[];
  }[];
  assert.deepEqual(outline[0], { k: "call", range: [0, 35, 0, 38], callee: [0, 35, 0, 36] });
  // Each `if` is a branch and its arm: the arm at the last level is written as opaque.
  let node = outline[1]!;
  for (let level = 1; level < MAX_DEPTH; level++) {
    assert.equal(node.k, level % 2 === 1 ? "branch" : "arm", `level ${level}`);
    node = node.children![0] as typeof node;
  }
  assert.equal(node.k, "opaque");
  assert.equal(node.children, undefined);
  assert.deepEqual(Object.keys(node).sort(), ["k", "range"]);
});

test("an outline at the limit is kept whole", (t) => {
  let body = "return g();";
  // The call sits at the last level, under its return and 15 branches and their arms.
  for (let i = 0; i < (MAX_DEPTH - 2) / 2; i++) body = `if (x) { ${body} }`;
  const root = project(t, {
    "src/deep.ts": `export function deep(x: boolean) { ${body} }\nfunction g() {}\n`,
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  assert.doesNotMatch(JSON.stringify(rowAt(indexed.out, 0, 16)!.outline), /opaque/);
  assert.match(JSON.stringify(rowAt(indexed.out, 0, 16)!.outline), /"k":"call"/);
});

test("the module's outline is its top-level code, up to the declarations with rows", (t) => {
  const root = project(t, {
    "src/m.ts": [
      "export function f(): number { return 1; }",
      "f();",
      "const a = f(), { b } = { b: f() };",
      "export default [() => f()];",
      "",
    ].join("\n"),
  });
  const indexed = index(t, root);
  assert.deepEqual(rowAt(indexed.out, 0, 0), {
    anchor: { file: "src/m.ts", line: 0, col: 0 },
    body: [0, 0, 4, 0],
    outline: [
      { k: "call", range: [1, 0, 1, 3], callee: [1, 0, 1, 1] },
      { k: "call", range: [2, 28, 2, 31], callee: [2, 28, 2, 29] },
      {
        k: "closure",
        range: [3, 16, 3, 25],
        children: [{ k: "call", range: [3, 22, 3, 25], callee: [3, 22, 3, 23] }],
      },
    ],
  });
  assert.deepEqual(rowAt(indexed.out, 2, 6)!.outline, [
    { k: "call", range: [2, 10, 2, 13], callee: [2, 10, 2, 11] },
  ]);
});

test("a class, an enum and a namespace outline what runs in them outside their members' rows", (t) => {
  const root = project(t, {
    "src/c.ts": [
      "export function f(): number { return 1; }",
      "function mix<T>(base: T): T { return base; }",
      "function deco(_: unknown) { return (_t: unknown, _k: string) => {}; }",
      "class Base { constructor() { f(); } }",
      "export class H extends mix(Base) {",
      "  static { f(); }",
      "  [Symbol.iterator]() { f(); return [][Symbol.iterator](); }",
      "  @deco(f()) m() {}",
      "}",
      "export enum E { A = f(), B }",
      "export namespace N { f(); export const v = f(); }",
      "",
    ].join("\n"),
    "tsconfig.json": JSON.stringify({
      compilerOptions: { experimentalDecorators: true },
      include: ["src"],
    }),
  });
  const indexed = index(t, root);
  const f = (line: number, col: number) => ({
    k: "call",
    range: [line, col, line, col + 3],
    callee: [line, col, line, col + 1],
  });
  assert.deepEqual(rowAt(indexed.out, 3, 6)!.outline, [], "Base's constructor has a row");
  assert.deepEqual(rowAt(indexed.out, 4, 13)!.outline, [
    { k: "call", range: [4, 23, 4, 32], callee: [4, 23, 4, 26] },
    { k: "closure", range: [5, 2, 5, 17], children: [f(5, 11)] },
    {
      k: "closure",
      range: [6, 2, 6, 60],
      children: [
        f(6, 24),
        {
          k: "exit",
          detail: "return",
          range: [6, 29, 6, 58],
          children: [{ k: "call", range: [6, 36, 6, 57] }],
        },
      ],
    },
  ]);
  // The decorator is the method's attribute; its call is in no outline.
  assert.deepEqual(rowAt(indexed.out, 7, 13), {
    anchor: { file: "src/c.ts", line: 7, col: 13 },
    body: [7, 2, 7, 19],
    attributes: ["deco"],
    outline: [],
  });
  assert.deepEqual(rowAt(indexed.out, 9, 12)!.outline, []);
  assert.deepEqual(rowAt(indexed.out, 9, 16)!.outline, [f(9, 20)]);
  assert.equal(rowAt(indexed.out, 9, 25)!.outline, undefined);
  assert.deepEqual(rowAt(indexed.out, 10, 17)!.outline, [f(10, 21)]);
  assert.deepEqual(rowAt(indexed.out, 10, 39)!.outline, [f(10, 43)]);
});

test("new names a declared constructor, an inherited one or the class itself", (t) => {
  const root = project(t, {
    "src/k.ts": [
      "export function f(): number { return 1; }",
      "class Plain { constructor() { f(); } }",
      "class Modified { public constructor() { f(); } }",
      "class Inherited extends Plain {}",
      "class Empty {}",
      "export const made = [new Plain(), new Modified(), new Inherited(), new Empty()];",
      "export function local() { class L {} return new L(); }",
      "",
    ].join("\n"),
  });
  const indexed = index(t, root);
  // The index refers to the class itself at `Empty`, which declares no constructor.
  assert.deepEqual(rowAt(indexed.out, 5, 13)!.outline, [
    { k: "call", range: [5, 21, 5, 32], callee: [5, 25, 5, 30] },
    { k: "call", range: [5, 34, 5, 48] },
    { k: "call", range: [5, 50, 5, 65], callee: [5, 50, 5, 53] },
    { k: "call", range: [5, 67, 5, 78], callee: [5, 71, 5, 76] },
  ]);
  // A local class is no symbol of the base.
  assert.deepEqual(rowAt(indexed.out, 6, 16)!.outline, [
    {
      k: "exit",
      detail: "return",
      range: [6, 37, 6, 52],
      children: [{ k: "call", range: [6, 44, 6, 51] }],
    },
  ]);
  // The modified constructor has no row; its body is the class's.
  assert.deepEqual(rowAt(indexed.out, 2, 6)!.outline, [
    {
      k: "closure",
      range: [2, 17, 2, 46],
      children: [{ k: "call", range: [2, 40, 2, 43], callee: [2, 40, 2, 41] }],
    },
  ]);
});

test("an unnamed class, object members and a string-named constructor get no ordinary row", (t) => {
  const root = project(t, {
    "src/a.ts": [
      "export function f(): number { return 1; }",
      "export default class { m() { f(); } }",
      "export const C = class { n() { f(); } };",
      'class Q { "constructor"(x: number) { f(); } }',
      "export const o = { om() { f(); }, op: () => f() };",
      "",
    ].join("\n"),
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const emitted = rows(indexed.out);
  assert.deepEqual(
    emitted
      .filter((row) => row.row === undefined)
      .map((row) => {
        const anchor = row.anchor as { line: number; col: number };
        return [anchor.line, anchor.col];
      }),
    [
      [0, 0],
      [0, 16],
      [2, 13],
      [3, 6],
      [4, 13],
    ],
  );
  assert.deepEqual(
    emitted.filter((row) => row.row === "identity"),
    [
      {
        row: "identity",
        anchor: { file: "src/a.ts", line: 4, col: 34 },
        key_stability: "positional",
        name: "op",
      },
    ],
  );
  // What they run is in the outline around them.
  const closure = (line: number, from: number, to: number, call: number) => ({
    k: "closure",
    range: [line, from, line, to],
    children: [
      { k: "call", range: [line, call, line, call + 3], callee: [line, call, line, call + 1] },
    ],
  });
  assert.deepEqual(rowAt(indexed.out, 0, 0)!.outline, [closure(1, 23, 35, 29)]);
  assert.deepEqual(rowAt(indexed.out, 2, 13)!.outline, [closure(2, 25, 37, 31)]);
  assert.deepEqual(rowAt(indexed.out, 3, 6)!.outline, [closure(3, 10, 43, 37)]);
  assert.deepEqual(rowAt(indexed.out, 4, 13)!.outline, [
    { ...closure(4, 19, 32, 26), name: [4, 19, 4, 21] },
    { ...closure(4, 38, 47, 44), name: [4, 34, 4, 36] },
  ]);
});

test("only direct closure declarations contribute a name range", (t) => {
  const root = project(t, {
    "src/a.ts": [
      "export function outer() {",
      "  /*🦀*/ const arrow = () => 0;",
      "  const expr = function inside() {};",
      "  function declared() {}",
      '  const object = { method() {}, "prop": () => 0, ["computed"]: () => 0 };',
      "  const { missing = () => 0 } = {};",
      "  let assigned; assigned = () => 0;",
      "  function signature(): number;",
      "  function signature() { return 0; }",
      "  return () => 0;",
      "}",
    ].join("\n"),
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const row = rowAt(indexed.out, 0, 16)!;
  assert.deepEqual(schemaErrors("syntax-fact.schema.json", row), []);
  const outline = row.outline as { k: string; name?: number[]; children?: unknown[] }[];
  assert.deepEqual(
    outline.filter((node) => node.k === "closure").map((node) => node.name),
    [
      [1, 15, 1, 20],
      [2, 8, 2, 12],
      [3, 11, 3, 19],
      [4, 19, 4, 25],
      [4, 32, 4, 38],
      undefined,
      undefined,
      undefined,
      undefined,
      [8, 11, 8, 20],
    ],
  );
  assert.deepEqual(outline.at(-1)?.children, [{ k: "closure", range: [9, 9, 9, 16] }]);
});

for (const [extension, tail] of [
  ["js", "  return f();"],
  ["jsx", "  return <div>{f()}</div>;"],
]) {
  test(`local closure names are present in .${extension} outlines`, (t) => {
    const root = project(t, {
      [`src/a.${extension}`]: [
        "export function outer() {",
        "  const f = () => 1;",
        "  function local() {}",
        tail,
        "}",
      ].join("\n"),
    });
    const indexed = index(t, root);
    assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
    assert.deepEqual((rowAt(indexed.out, 0, 16)!.outline as unknown[]).slice(0, 2), [
      { k: "closure", range: [1, 12, 1, 19], name: [1, 8, 1, 9] },
      { k: "closure", range: [2, 2, 2, 21], name: [2, 11, 2, 16] },
    ]);
  });
}
