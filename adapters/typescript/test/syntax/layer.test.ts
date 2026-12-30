import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
import { index, schemaErrors, scratch, writeTree } from "../support/world.ts";
import { project, rows, rowAt } from "./support.ts";

test("every row the layer writes is valid against its schema", (t) => {
  const root = project(t, {
    "src/a.ts":
      "export function f(x: number) { if (x) { return g(); } }\nfunction g() { return 1; }\n",
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  for (const row of rows(indexed.out)) {
    assert.deepEqual(schemaErrors("syntax-fact.schema.json", row), [], JSON.stringify(row));
  }
});

test("a file that does not parse is skipped, and the others keep their rows", (t) => {
  const root = project(t, {
    "src/good.ts": "export function good() {}\n",
    "src/broken.ts": "export function broken( {\n",
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, {
    status: "ok",
    skipped: [{ file: "src/broken.ts", code: "parse-failed" }],
  });
  assert.deepEqual(
    [...new Set(rows(indexed.out).map((row) => (row.anchor as { file: string }).file))],
    ["src/good.ts"],
  );
});

test("TypeScript-only syntax in a JavaScript file skips that file", (t) => {
  const root = project(t, {
    "src/typed.js": "export let x: number = 1;\n",
    "src/plain.js": "export let y = 1;\n",
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, {
    status: "ok",
    skipped: [{ file: "src/typed.js", code: "parse-failed" }],
  });
});

test("a JSON file that does not parse is skipped, and one that does has the module's row", (t) => {
  const root = project(t, {
    "src/a.ts": "export const a = 1;\n",
    "src/broken.json": '{ "a": 1, "b" 2 }\n',
    "src/data.json": '{ "a": [{ "b": 1 }, { "b": 2 }] }\n',
    "src/text.json": '"use client"\n',
  });
  fs.writeFileSync(
    path.join(root, "tsconfig.json"),
    '{"compilerOptions":{"module":"nodenext","resolveJsonModule":true},"include":["src","src/*.json"]}',
  );
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, {
    status: "ok",
    skipped: [{ file: "src/broken.json", code: "parse-failed" }],
  });
  const inJson = rows(indexed.out).filter((row) =>
    (row.anchor as { file: string }).file.endsWith(".json"),
  );
  assert.deepEqual(
    inJson.filter(({ row }) => row !== "identity"),
    ["src/data.json", "src/text.json"].map((file) => ({
      anchor: { file, line: 0, col: 0 },
      body: [0, 0, 1, 0],
      outline: [],
    })),
  );
  assert.deepEqual(
    inJson.filter(({ row }) => row === "identity").map(({ name }) => name),
    ["a", "b", "b"],
  );
});

test("a failed base fails the syntax layer as base-failed and writes no syntax.jsonl", (t) => {
  const root = path.join(scratch(t), "root");
  writeTree(root, { "src/a.ts": "export const a = 1;\n" });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, {
    status: "failed",
    diagnostics: [{ code: "base-failed" }],
  });
  assert.deepEqual(fs.readdirSync(indexed.out), ["result.json"]);
});

test("with --layers base the syntax layer is neither run nor answered", (t) => {
  const root = project(t, { "src/a.ts": "export const a = 1;\n" });
  const indexed = index(t, root, "base");
  assert.equal(indexed.result.layers.syntax, undefined);
  assert.equal(fs.existsSync(path.join(indexed.out, "syntax.jsonl")), false);
});

test("rows are in the order of their file and position, whatever order the index lists documents in", (t) => {
  const root = project(t, {
    "tsconfig.json": JSON.stringify({ files: ["src/z.ts", "src/a.ts"] }),
    "src/z.ts": "export const z = 1;\n",
    "src/a.ts": "// A comment before the first token.\nexport const a = 1;\n",
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  assert.deepEqual(
    rows(indexed.out).map((row) => row.anchor),
    [
      { file: "src/a.ts", line: 0, col: 0 },
      { file: "src/a.ts", line: 1, col: 13 },
      { file: "src/z.ts", line: 0, col: 0 },
      { file: "src/z.ts", line: 0, col: 13 },
    ],
  );
  // The module is anchored at the file's start, where the index defines it, and its body runs
  // from its first token, as the extent scip-typescript gives it.
  assert.deepEqual(rowAt(indexed.out, 0, 0)!.body, [1, 0, 2, 0]);
});
