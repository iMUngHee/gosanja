import assert from "node:assert/strict";
import * as path from "node:path";
import { test } from "node:test";
import { create } from "@bufbuild/protobuf";
import { DocumentSchema, OccurrenceSchema, SymbolRole } from "@scip-code/scip";
import { MAX_DEPTH, syntaxLayer } from "../../src/syntax/layer.ts";
import type { OutlineNode } from "../../src/syntax/outline.ts";
import { index, scratch } from "../support/world.ts";
import { project, rows, rowAt } from "./support.ts";

test("local JSX targets follow the opening tag's lexical binding", (t) => {
  const source = [
    "export function View(callback: () => null) {",
    "  const Local = () => null;",
    "  let Changed = () => null;",
    "  [Changed] = [callback];",
    "  { const Local = callback; <Local />; }",
    "  <Changed />;",
    "  <Local>{Local()}</Local>;",
    "  return <Local />;",
    "}",
    "",
  ].join("\n");
  const indexed = index(t, project(t, { "src/view.tsx": source }), "base,syntax");
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const outline = rowAt(indexed.out, 0, 16)!.outline as OutlineNode[];
  const target = [1, 8, 1, 13];
  assert.deepEqual(outline.slice(2), [
    {
      k: "jsx",
      range: [6, 2, 6, 26],
      tag: [6, 3, 6, 8],
      target,
      children: [{ k: "call", range: [6, 10, 6, 17], callee: [6, 10, 6, 15], target }],
    },
    {
      k: "exit",
      detail: "return",
      range: [7, 2, 7, 19],
      children: [{ k: "jsx", range: [7, 9, 7, 18], tag: [7, 10, 7, 15], target }],
    },
  ]);
});

test("local JSX targets keep calls at the outline depth limit", (t) => {
  const source = [
    "export function View(condition: boolean) {",
    "  const Local = () => null;",
    ...Array.from({ length: MAX_DEPTH / 2 - 1 }, () => "if (condition) {"),
    "  return <Local>{Local()}</Local>;",
    ...Array.from({ length: MAX_DEPTH / 2 - 1 }, () => "}"),
    "}",
    "",
  ].join("\n");
  const indexed = index(t, project(t, { "src/view.tsx": source }), "base,syntax");
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  let [closure, branch] = rowAt(indexed.out, 0, 16)!.outline as OutlineNode[];
  assert.equal(closure!.k, "closure");
  for (let i = 0; i < MAX_DEPTH / 2 - 1; i++) {
    assert.equal(branch!.k, "branch");
    [branch] = branch!.children![0]!.children!;
  }
  assert.equal(branch!.k, "exit");
  const line = MAX_DEPTH / 2 + 1;
  assert.deepEqual(branch!.children, [
    { k: "call", range: [line, 17, line, 24], callee: [line, 17, line, 22], target: closure!.name },
  ]);
});

test("local call targets follow lexical bindings and exclude writes and indirect calls", (t) => {
  const source = [
    "export function outer(callback: () => void) {",
    "  const stable = () => {};",
    "  stable();",
    "  let changed = () => {};",
    "  changed();",
    "  [changed] = [() => {}];",
    "  changed();",
    "  function named() { named(); }",
    "  named();",
    "  function overwritten() {}",
    "  overwritten = () => {};",
    "  overwritten();",
    "  { const stable = callback; stable(); }",
    "  const alias = stable;",
    "  alias();",
    "  const object = { method() {} };",
    "  object.method();",
    "  callback();",
    String.raw`  st\u0061ble();`,
    "  function many(x: number): void;",
    "  function many(x: string): void;",
    "  function many(x: number | string) {}",
    "  many(0);",
    "}",
    "",
  ].join("\n");
  const indexed = index(t, project(t, { "src/a.ts": source }), "base,syntax");
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const outline = rowAt(indexed.out, 0, 16)!.outline as OutlineNode[];
  const calls: { callee?: number[]; target?: number[] }[] = [];
  const stack = [...outline];
  while (stack.length > 0) {
    const node = stack.shift()!;
    if (node.k === "call") calls.push(node);
    stack.unshift(...(node.children ?? []));
  }
  assert.deepEqual(
    calls.filter((node) => node.target).map((node) => [node.callee, node.target]),
    [
      [
        [2, 2, 2, 8],
        [1, 8, 1, 14],
      ],
      [
        [7, 21, 7, 26],
        [7, 11, 7, 16],
      ],
      [
        [8, 2, 8, 7],
        [7, 11, 7, 16],
      ],
    ],
  );
  assert.equal(calls.length, 12);
});

test("local call targets stay within the emitted outline and exclude dynamic lookup", (t) => {
  const root = project(t, {
    "src/cut.ts": [
      "export function outer(condition: boolean) {",
      ...Array.from({ length: MAX_DEPTH }, () => "if (condition) {"),
      "var hidden = () => {};",
      ...Array.from({ length: MAX_DEPTH }, () => "}"),
      "hidden();",
      "}",
      "",
    ].join("\n"),
    "src/eval.ts": 'export function outer() { let f = () => {}; (eval)("f = g"); f(); }\n',
    "src/with.js": "function outer(object) { const f = () => {}; with (object) {} f(); }\n",
    "src/plain.cjs": "function outer() { const f = () => {}; f(); }\n",
    "src/plain.js": "function outer() { const f = () => {}; f(); }\n",
    "src/tag.ts":
      "export function outer() { const tag = () => {}; tag`hi`; }\nexport interface Empty {}\n",
  });
  const indexed = index(t, root, "base,syntax");
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const byFile = new Map(
    rows(indexed.out)
      .filter((row) => (row.anchor as { line: number }).line === 0)
      .map((row) => [(row.anchor as { file: string }).file, JSON.stringify(row.outline)]),
  );
  for (const file of ["src/cut.ts", "src/eval.ts", "src/with.js"]) {
    const outline = byFile.get(file)!;
    assert.match(outline, /"k":"call"/, file);
    assert.doesNotMatch(outline, /"target"/, file);
  }
  assert.match(byFile.get("src/tag.ts")!, /"target":\[/);
  assert.match(byFile.get("src/plain.cjs")!, /"target":\[/);
  assert.match(byFile.get("src/plain.js")!, /"target":\[/);
});

test("local call targets preserve global SCIP references and script bindings stay unresolved", (t) => {
  const root = scratch(t);
  const closure = "const helper = () => {};\nhelper();\n";
  const output = syntaxLayer(
    [
      { rel: "global.js", text: closure },
      { rel: "module.mjs", text: "export {};\n" + closure },
      { rel: "indexed.mjs", text: "export {};\n" + closure, indexed: true },
    ].map(({ rel, text, indexed }) => {
      const symbol = "scip-typescript npm probe 1.0.0 `" + rel + "`/";
      return {
        rel,
        abs: path.join(root, rel),
        text,
        document: create(DocumentSchema, {
          relativePath: rel,
          occurrences: [
            create(OccurrenceSchema, {
              symbol,
              range: [0, 0, 0],
              symbolRoles: SymbolRole.Definition,
            }),
            ...(indexed
              ? [create(OccurrenceSchema, { symbol: symbol + "helper().", range: [2, 0, 6] })]
              : []),
          ],
        }),
      };
    }),
  );
  assert.deepEqual(output.entry, { status: "ok" });
  assert.deepEqual(
    output.rows.flatMap((row) => {
      if ("row" in row) return [];
      return (row.outline ?? [])
        .filter((node) => node.target !== undefined)
        .map((node) => [row.anchor.file, node.callee, node.target]);
    }),
    [["module.mjs", [2, 0, 2, 6], [1, 6, 1, 12]]],
  );
});
