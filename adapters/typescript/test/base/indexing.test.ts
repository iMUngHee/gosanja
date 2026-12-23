import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
import { readStream } from "../../src/scip.ts";
import { copyFixture, index, schemaErrors, scratch, treeHash } from "../support/world.ts";
import { project, base } from "./support.ts";

test("only written unresolved module specifiers are reported, also in a base-only run", (t) => {
  const source = [
    'import type { Named } from "ambient";',
    'import type { Named as Missing } from "missing-type";',
    'import "@app/config";',
    'import "./component.svelte";',
    'import "conditional";',
    'import "untyped";',
    'export * from "missing-export";',
    'export const load = () => import("missing-dynamic");',
  ].join("\n");
  const commonjs = [
    'require("conditional");',
    'require("missing-require");',
    'function custom(require) { require("local-call"); }',
  ].join("\n");
  const root = project(t, {
    "package.json": '{"name":"probe","version":"1.0.0","type":"module"}',
    "tsconfig.json": JSON.stringify({
      compilerOptions: { module: "NodeNext", allowJs: true, paths: { "@app/*": ["./src/*.ts"] } },
      include: ["src"],
    }),
    "src/index.ts": source,
    "src/required.cjs": commonjs,
    "src/config.ts": "export const config = 1;",
    "src/ambient.d.ts": [
      'declare module "ambient" { export type Named = number; }',
      'declare module "*.svelte" { const component: unknown; export default component; }',
    ].join("\n"),
    "node_modules/conditional/package.json":
      '{"name":"conditional","version":"1.0.0","exports":{".":{"import":"./imported.d.mts","require":"./required.d.cts"}}}',
    "node_modules/conditional/imported.d.mts": "export declare const which: number;",
    "node_modules/conditional/required.d.cts": "export declare const which: number;",
    "node_modules/untyped/package.json": '{"name":"untyped","version":"1.0.0","main":"index.js"}',
    "node_modules/untyped/index.js": "module.exports = {};",
  });
  const indexed = index(t, root, "base");
  assert.equal(indexed.status, 0, indexed.stderr);
  assert.deepEqual(base(indexed), { status: "ok" });
  assert.deepEqual(schemaErrors("adapter-result.schema.json", indexed.result), []);
  const sources = new Map([
    ["src/index.ts", source],
    ["src/required.cjs", commonjs],
  ]);
  assert.deepEqual(
    indexed.result.unresolved_modules?.map(([file, line, from, endLine, to]) => {
      assert.equal(line, endLine);
      return [file, line, sources.get(file)!.split("\n")[line]!.slice(from, to)];
    }),
    [
      ["src/index.ts", 1, '"missing-type"'],
      ["src/index.ts", 6, '"missing-export"'],
      ["src/index.ts", 7, '"missing-dynamic"'],
      ["src/required.cjs", 1, '"missing-require"'],
    ],
  );
});

test("empty written module specifiers cover their delimiters", (t) => {
  const sources = {
    "src/imports.ts": [
      'import /* 🦀 */ { missing } from "";',
      'export const ordinary = "";',
      "export * from '';",
      'export const dynamic = () => import("");',
      'import alsoMissing = require("");',
      'export type Missing = import("").Item;',
    ].join("\n"),
    "src/loader.cjs": [
      "require('');",
      'function shadowed(require) { return require(""); }',
      "module.exports = shadowed;",
    ].join("\n"),
  };
  const root = project(t, {
    "package.json": '{"name":"probe","version":"1.0.0"}',
    "tsconfig.json": '{"compilerOptions":{"allowJs":true},"include":["src"]}',
    ...sources,
  });
  const indexed = index(t, root, "base");
  assert.equal(indexed.status, 0, indexed.stderr);
  assert.deepEqual(base(indexed), { status: "ok" });
  assert.deepEqual(schemaErrors("adapter-result.schema.json", indexed.result), []);
  const lines = new Map(
    Object.entries(sources).map(([file, source]) => [file, source.split("\n")]),
  );
  assert.deepEqual(
    indexed.result.unresolved_modules?.map(([file, startLine, startCol, endLine, endCol]) => {
      assert.equal(startLine, endLine);
      return [file, startLine, lines.get(file)![startLine]!.slice(startCol, endCol)];
    }),
    [
      ["src/imports.ts", 0, '""'],
      ["src/imports.ts", 2, "''"],
      ["src/imports.ts", 3, '""'],
      ["src/imports.ts", 4, '""'],
      ["src/imports.ts", 5, '""'],
      ["src/loader.cjs", 0, "''"],
    ],
  );
});

test("a project indexes with the pinned indexer, leaves its tree as it was and keeps only the protocol files", (t) => {
  const root = path.join(scratch(t), "ts-basic");
  copyFixture("ts-basic", root);
  const before = treeHash(root);
  const indexed = index(t, root, "base");
  assert.equal(indexed.status, 0, indexed.stderr);
  assert.deepEqual(schemaErrors("adapter-result.schema.json", indexed.result), []);
  assert.deepEqual(indexed.result, {
    contract: "0.8",
    layers: { base: { status: "ok" } },
    tools: [
      { name: "scip-typescript", version: "0.6.2+gosanja.10" },
      { name: "typescript", version: "6.0.3" },
    ],
  });
  assert.deepEqual(fs.readdirSync(indexed.out).sort(), ["index.scip", "result.json"]);
  assert.deepEqual(treeHash(root), before);
  const documents = readStream(
    fs.readFileSync(path.join(indexed.out, "index.scip")),
  ).fields.flatMap((field) => (field.document ? [field.document.relativePath] : []));
  assert.deepEqual(documents, ["src/index.ts"]);
});

test("with --layers base nothing but the base is asked and answered", (t) => {
  const root = path.join(scratch(t), "ts-basic");
  copyFixture("ts-basic", root);
  const indexed = index(t, root, "base");
  assert.deepEqual(Object.keys(indexed.result.layers), ["base"]);
  assert.deepEqual(fs.readdirSync(indexed.out).sort(), ["index.scip", "result.json"]);
});
