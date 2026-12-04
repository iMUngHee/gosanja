import assert from "node:assert/strict";
import { test } from "node:test";
import type { OutlineNode } from "../../src/syntax/outline.ts";
import { index, schemaErrors } from "../support/world.ts";
import { project, rows, rowAt } from "./support.ts";

test("short-circuit expressions keep the parser tree and put the right operand in an arm", (t) => {
  const root = project(t, {
    "src/a.ts": `export function f(x: number | undefined) {
  a() && b() && c();
  a() || b();
  x ?? b();
  box().value &&= b();
  box().value ||= b();
  box().value ??= 0;
  a() & b();
  box()?.read();
}
function a() { return 1; }
function b() { return 2; }
function c() { return 3; }
function box() { return { value: 1, read: a }; }
`,
    "src/view.jsx": `export function View(show) {
  return show && <span>{label()}</span>;
}
function label() { return "ready"; }
`,
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const outline = rowAt(indexed.out, 0, 16)!.outline as OutlineNode[];
  assert.deepEqual(
    outline.map(({ k, detail }) => [k, detail]),
    [
      ["branch", "&&"],
      ["branch", "||"],
      ["branch", "??"],
      ["branch", "&&="],
      ["branch", "||="],
      ["branch", "??="],
      ["call", undefined],
      ["call", undefined],
      ["call", undefined],
    ],
  );
  const [chain, ...rest] = outline;
  assert.deepEqual(chain, {
    k: "branch",
    detail: "&&",
    range: [1, 2, 1, 19],
    children: [
      {
        k: "branch",
        detail: "&&",
        range: [1, 2, 1, 12],
        children: [
          { k: "call", range: [1, 2, 1, 5], callee: [1, 2, 1, 3] },
          {
            k: "arm",
            range: [1, 9, 1, 12],
            children: [{ k: "call", range: [1, 9, 1, 12], callee: [1, 9, 1, 10] }],
          },
        ],
      },
      {
        k: "arm",
        range: [1, 16, 1, 19],
        children: [{ k: "call", range: [1, 16, 1, 19], callee: [1, 16, 1, 17] }],
      },
    ],
  });
  assert.deepEqual(
    rest
      .slice(0, 5)
      .map((branch) =>
        branch.children!.map(({ k, range, children }) => [
          k,
          range,
          children?.map((node) => node.k),
        ]),
      ),
    [
      [
        ["call", [2, 2, 2, 5], undefined],
        ["arm", [2, 9, 2, 12], ["call"]],
      ],
      [["arm", [3, 7, 3, 10], ["call"]]],
      [
        ["call", [4, 2, 4, 7], undefined],
        ["arm", [4, 18, 4, 21], ["call"]],
      ],
      [
        ["call", [5, 2, 5, 7], undefined],
        ["arm", [5, 18, 5, 21], ["call"]],
      ],
      [
        ["call", [6, 2, 6, 7], undefined],
        ["arm", [6, 18, 6, 19], undefined],
      ],
    ],
  );
  const view = rows(indexed.out).find(({ anchor }) => {
    const { file, line, col } = anchor as { file: string; line: number; col: number };
    return file === "src/view.jsx" && line === 0 && col === 16;
  });
  const [jsxReturn] = view!.outline as OutlineNode[];
  assert.deepEqual(jsxReturn!.children, [
    {
      k: "branch",
      detail: "&&",
      range: [1, 9, 1, 39],
      children: [
        {
          k: "arm",
          range: [1, 17, 1, 39],
          children: [{ k: "call", range: [1, 24, 1, 31], callee: [1, 24, 1, 29] }],
        },
      ],
    },
  ]);
});

test("a call in a parameter's default value, a destructuring pattern's, or an arrow's expression body, is in the definition's outline", (t) => {
  const root = project(t, {
    "src/a.ts": [
      "export function g() { return 1; }",
      "export function withDefault(a: number = g()) { return a; }",
      "export const arrowDefault = (a: number = g()) => a;",
      "export const expressionBody = () => g();",
      "export function pattern({ a = g() } = {}, [b = g()] = [], c = g()) { return a + b + c; }",
      "",
    ].join("\n"),
  });
  const indexed = index(t, root);
  const outlines = new Map(
    rows(indexed.out).map((row) => [(row.anchor as { line: number }).line, row.outline]),
  );
  assert.deepEqual(outlines.get(1), [
    { k: "call", range: [1, 40, 1, 43], callee: [1, 40, 1, 41] },
    { k: "exit", detail: "return", range: [1, 47, 1, 56] },
  ]);
  assert.deepEqual(outlines.get(2), [{ k: "call", range: [2, 41, 2, 44], callee: [2, 41, 2, 42] }]);
  assert.deepEqual(outlines.get(3), [{ k: "call", range: [3, 36, 3, 39], callee: [3, 36, 3, 37] }]);
  // Defaults inside a destructuring pattern, in source order, before the pattern's own default.
  assert.deepEqual(outlines.get(4), [
    { k: "call", range: [4, 30, 4, 33], callee: [4, 30, 4, 31] },
    { k: "call", range: [4, 47, 4, 50], callee: [4, 47, 4, 48] },
    { k: "call", range: [4, 62, 4, 65], callee: [4, 62, 4, 63] },
    { k: "exit", detail: "return", range: [4, 69, 4, 86] },
  ]);
});

test("using and await using are a variable's qualifiers as written", (t) => {
  const root = project(t, {
    "src/a.ts": [
      "declare const r: Disposable & AsyncDisposable;",
      "using plain = r;",
      "await using later = r;",
      "export {};",
      "",
    ].join("\n"),
  });
  const indexed = index(t, root);
  const qualifiers = new Map(
    rows(indexed.out).map((row) => [(row.anchor as { line: number }).line, row.qualifiers]),
  );
  assert.deepEqual(qualifiers.get(1), ["using"]);
  assert.deepEqual(qualifiers.get(2), ["await using"]);
});

test("each declarator of a statement has its own body, and the facts written are as written", (t) => {
  const root = project(t, {
    "src/a.ts": [
      "export function f(): number { return 1; }",
      "export const a = 1, b = f();",
      "export const enum K { A = 1 }",
      "function d(..._: unknown[]) { return (..._x: unknown[]) => {}; }",
      "export class W { @(d)() x() {} @d.call y() {} }",
      "",
    ].join("\n"),
    "tsconfig.json": JSON.stringify({
      compilerOptions: { experimentalDecorators: true },
      include: ["src"],
    }),
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  assert.deepEqual(rowAt(indexed.out, 1, 13), {
    anchor: { file: "src/a.ts", line: 1, col: 13 },
    body: [1, 13, 1, 18],
    visibility: "export",
    qualifiers: ["const"],
    outline: [],
  });
  assert.deepEqual(rowAt(indexed.out, 1, 20)!.body, [1, 20, 1, 27]);
  assert.deepEqual(rowAt(indexed.out, 2, 18), {
    anchor: { file: "src/a.ts", line: 2, col: 18 },
    body: [2, 0, 2, 29],
    visibility: "export",
    qualifiers: ["const"],
    outline: [],
  });
  // A decorator that is not a name or a property path of names gives no attribute.
  assert.equal(rowAt(indexed.out, 4, 24)!.attributes, undefined);
  assert.deepEqual(rowAt(indexed.out, 4, 39)!.attributes, ["d.call"]);
});

test("a try without catch or without finally has the arms it has, and a named function called where it is written has no callee", (t) => {
  const root = project(t, {
    "src/a.ts": [
      "export function f(): number { return 1; }",
      "export function t() { try { f(); } finally { f(); } try { f(); } catch { f(); } }",
      "export const v = function g() { return 1; }();",
      "",
    ].join("\n"),
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const call = (col: number) => ({
    k: "call",
    range: [1, col, 1, col + 3],
    callee: [1, col, 1, col + 1],
  });
  assert.deepEqual(rowAt(indexed.out, 1, 16)!.outline, [
    {
      k: "branch",
      detail: "try",
      range: [1, 22, 1, 51],
      children: [
        { k: "arm", detail: "try", range: [1, 26, 1, 34], children: [call(28)] },
        { k: "arm", detail: "finally", range: [1, 43, 1, 51], children: [call(45)] },
      ],
    },
    {
      k: "branch",
      detail: "try",
      range: [1, 52, 1, 79],
      children: [
        { k: "arm", detail: "try", range: [1, 56, 1, 64], children: [call(58)] },
        { k: "arm", detail: "catch", range: [1, 65, 1, 79], children: [call(73)] },
      ],
    },
  ]);
  const [iife] = rowAt(indexed.out, 2, 13)!.outline as Record<string, unknown>[];
  assert.equal(iife!.k, "call");
  assert.deepEqual(iife!.range, [2, 17, 2, 45]);
  assert.equal(iife!.callee, undefined);
});

test("directive prologues preserve literal spelling and belong to their own file or function", (t) => {
  const source = [
    "/* banner */ 'use client';",
    String.raw`"keep \x65scapes";`,
    "'use client';",
    "'';",
    "export async function action() {",
    "  'use server';",
    "  'another';",
    "  return 1;",
    "  'after return';",
    "}",
    "export const arrow = async () => { 'use server'; };",
    "export const withNested = () => { return (() => { 'nested directive'; })(); };",
    "export function stopped() { ; 'use server'; }",
    "export function parenthesized() { ('use server'); 'second'; }",
    "export function templated() { `use server`; 'second'; }",
    "export function block() { { 'ordinary block'; } }",
    "'after the declarations';",
  ];
  const indexed = index(
    t,
    project(t, { "src/directives.ts": source.join("\n") + "\n" }),
    "base,syntax",
  );
  assert.equal(indexed.result.layers.syntax?.status, "ok", indexed.stderr);
  const facts = (line: number, name: string) => {
    const row = rowAt(indexed.out, line, source[line]!.indexOf(name));
    assert.ok(row, name);
    return row;
  };
  assert.deepEqual(rowAt(indexed.out, 0, 0)?.directives, [
    "use client",
    String.raw`keep \x65scapes`,
    "use client",
    "",
  ]);
  assert.deepEqual(facts(4, "action").directives, ["use server", "another"]);
  assert.deepEqual(facts(10, "arrow").directives, ["use server"]);
  const enclosing = facts(11, "withNested");
  assert.ok(!Object.hasOwn(enclosing, "directives"));
  assert.match(
    JSON.stringify(enclosing.outline),
    /"k":"closure"[^}]*"directives":\["nested directive"\]/,
  );
  for (const [line, name] of [
    [12, "stopped"],
    [13, "parenthesized"],
    [14, "templated"],
    [15, "block"],
  ] as const) {
    assert.ok(!Object.hasOwn(facts(line, name), "directives"), name);
  }
  for (const row of rows(indexed.out)) {
    assert.deepEqual(schemaErrors("syntax-fact.schema.json", row), []);
  }
});
