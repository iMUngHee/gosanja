import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
import { readGraph } from "../../src/project.ts";
import { readStream } from "../../src/scip.ts";
import { copyFixture, index, scratch, writeTree } from "../support/world.ts";
import { project, base } from "./support.ts";

test("a missing referenced config is reported, and the rest is indexed", (t) => {
  const root = project(t, {
    "tsconfig.json": '{"files":["a.ts"],"references":[{"path":"./gone"}]}',
    "a.ts": "export const a = 1;\n",
  });
  const indexed = index(t, root);
  assert.deepEqual(base(indexed), {
    status: "ok",
    diagnostics: [{ code: "reference-config-invalid" }],
  });
  assert.deepEqual(documentsOf(indexed), ["a.ts"]);
});

test("a solution root that selects no file is indexed through its references", (t) => {
  const root = project(t, {
    "tsconfig.json": '{"files":[],"references":[{"path":"./p"}]}',
    "p/package.json": '{"name":"p","version":"1.0.0"}',
    "p/tsconfig.json": '{"compilerOptions":{"composite":true},"files":["a.ts"]}',
    "p/a.ts": "export const a = 1;\n",
  });
  const indexed = index(t, root);
  assert.deepEqual(base(indexed), { status: "ok" });
  assert.deepEqual(documentsOf(indexed), ["p/a.ts"]);
});

test("a project loads what its options let the compiler load, and lists the rest as omitted", (t) => {
  for (const [options, files, documents, skipped] of [
    [
      {},
      { "a.ts": "export const a = 1;\n", "b.js": "export const b = 1;\n" },
      ["a.ts"],
      [{ file: "b.js", code: "configured-source-omitted" }],
    ],
    [{ jsx: "preserve" }, { "a.tsx": "export const a = <b />;\n" }, ["a.tsx"], undefined],
    [
      {},
      { "a.mts": "export const a = 1;\n", "b.cts": "export const b = 1;\n" },
      ["a.mts", "b.cts"],
      undefined,
    ],
    [{ allowJs: true }, { "a.mjs": "export const a = 1;\n" }, ["a.mjs"], undefined],
    [{ allowJs: true }, { "a.cjs": "exports.a = 1;\n" }, ["a.cjs"], undefined],
    [
      { allowJs: true, jsx: "preserve" },
      { "a.jsx": "export const a = <b />;\n" },
      ["a.jsx"],
      undefined,
    ],
    [{ allowJs: true }, { "a.js": "export const a = 1;\n" }, ["a.js"], undefined],
    [
      { resolveJsonModule: true },
      { "a.json": "{}\n" },
      [],
      [{ file: "a.json", code: "unsupported-document" }],
    ],
  ] as const) {
    const root = project(t, {
      "tsconfig.json": JSON.stringify({ compilerOptions: options, files: Object.keys(files) }),
      ...files,
    });
    const indexed = index(t, root, "base");
    const expected = skipped === undefined ? { status: "ok" } : { status: "ok", skipped };
    assert.deepEqual(base(indexed), expected, Object.keys(files).join(" "));
    assert.deepEqual(documentsOf(indexed), documents, Object.keys(files).join(" "));
  }
});

test("a referenced jsconfig.json takes the indexer's JavaScript defaults only with compilerOptions", (t) => {
  for (const [jsconfig, documents] of [
    ['{"compilerOptions":{},"include":["*.js"]}', ["a.ts", "js/j.js"]],
    ['{"compilerOptions":{},"files":["j.js"]}', ["a.ts", "js/j.js"]],
    ['{"include":["*.js"]}', ["a.ts"]],
  ] as const) {
    const root = project(t, {
      "tsconfig.json": '{"files":["a.ts"],"references":[{"path":"./js/jsconfig.json"}]}',
      "a.ts": "export const a = 1;\n",
      "js/package.json": '{"name":"js","version":"1.0.0"}',
      "js/jsconfig.json": jsconfig,
      "js/j.js": "export const j = 1;\n",
    });
    const indexed = index(t, root, "base");
    assert.deepEqual(base(indexed), { status: "ok" }, jsconfig);
    assert.deepEqual(documentsOf(indexed), documents, jsconfig);
  }
});

test("a referenced project of Svelte components alone is not refused", (t) => {
  const root = project(t, {
    "tsconfig.json": '{"files":["a.ts"],"references":[{"path":"./s"}]}',
    "a.ts": "export const a = 1;\n",
    "s/package.json": '{"name":"s","version":"1.0.0"}',
    "s/tsconfig.json": '{"include":["*.svelte"]}',
    "s/B.svelte": '<script lang="ts">export let x: number;</script>\n',
  });
  const indexed = index(t, root, "base");
  assert.deepEqual(base(indexed), {
    status: "ok",
    skipped: [{ file: "s/B.svelte", code: "unsupported-document" }],
  });
});

function documentsOf(indexed: ReturnType<typeof index>): string[] {
  return readStream(fs.readFileSync(path.join(indexed.out, "index.scip")))
    .fields.flatMap((field) => (field.document ? [field.document.relativePath] : []))
    .sort();
}

test("a referenced config with an error is skipped as the indexer skips it, and said so", (t) => {
  const root = project(t, {
    "tsconfig.json": '{"include":["src"],"references":[{"path":"./sub"}]}',
    "src/a.ts": "export const a = 1;\n",
    "sub/tsconfig.json": '{"compilerOptions":{"bogusOpt":true},"include":["b.ts"]}',
    "sub/b.ts": "export const b = 2;\n",
  });
  const indexed = index(t, root);
  assert.deepEqual(base(indexed), {
    status: "ok",
    diagnostics: [{ code: "reference-config-invalid" }],
  });
});

test("a directory whose name begins with two dots is inside the root", (t) => {
  const root = project(t, {
    "tsconfig.json": '{"files":["src/m.ts","..lib/a.ts"],"references":[{"path":"./..sub"}]}',
    "src/m.ts": 'import { f } from "../..lib/a";\nexport const v = f();\n',
    "..lib/a.ts": "export function f() { return 1; }\n",
    "..sub/package.json": '{"name":"sub","version":"1.0.0"}',
    "..sub/tsconfig.json": '{"files":["b.ts"]}',
    "..sub/b.ts": "export const b = 2;\n",
  });
  const indexed = index(t, root);
  assert.deepEqual(base(indexed), { status: "ok" });
  const documents = readStream(fs.readFileSync(path.join(indexed.out, "index.scip")))
    .fields.flatMap((field) => (field.document ? [field.document.relativePath] : []))
    .sort();
  assert.deepEqual(documents, ["..lib/a.ts", "..sub/b.ts", "src/m.ts"]);
});

test("a referenced project without a named package.json is kept and listed as identity-split", (t) => {
  const root = project(t, {
    "tsconfig.json": '{"include":["src"],"references":[{"path":"./packages/lib"}]}',
    "src/main.ts": 'import { libf } from "../packages/lib/src/lib.ts";\nexport const v = libf();\n',
    "packages/lib/tsconfig.json":
      '{"compilerOptions":{"composite":true,"allowImportingTsExtensions":true,"noEmit":true},"include":["src"]}',
    "packages/lib/src/lib.ts": "export function libf() { return 1; }\n",
  });
  const indexed = index(t, root);
  assert.deepEqual(base(indexed), {
    status: "ok",
    skipped: [{ file: "packages/lib/src/lib.ts", code: "identity-split" }],
  });
  const documents = readStream(fs.readFileSync(path.join(indexed.out, "index.scip")))
    .fields.flatMap((field) => (field.document ? [field.document.relativePath] : []))
    .sort();
  assert.deepEqual(documents, ["packages/lib/src/lib.ts", "src/main.ts"]);
});

test("a referenced project with a named package.json has the scope's identities", (t) => {
  const root = project(t, {
    "tsconfig.json": '{"include":["src"],"references":[{"path":"./packages/lib"}]}',
    "src/main.ts": 'import { libf } from "../packages/lib/src/lib.ts";\nexport const v = libf();\n',
    "packages/lib/package.json": '{"name":"lib","version":"0.2.0"}',
    "packages/lib/tsconfig.json":
      '{"compilerOptions":{"composite":true,"allowImportingTsExtensions":true,"noEmit":true},"include":["src"]}',
    "packages/lib/src/lib.ts": "export function libf() { return 1; }\n",
  });
  const indexed = index(t, root);
  assert.deepEqual(base(indexed), { status: "ok" });
});

test("a config reached by several spellings is one project", (t) => {
  const root = scratch(t);
  writeTree(root, {
    "tsconfig.json": '{"include":["src"],"references":[{"path":"."},{"path":"./tsconfig.json"}]}',
    "src/a.ts": "export const a = 1;\n",
  });
  const graph = readGraph(root);
  assert.equal(graph.ok, true);
  if (graph.ok)
    assert.deepEqual(
      graph.projects.map((project) => project.rel),
      ["tsconfig.json"],
    );
});

test("ts-flow without the lib's package.json keeps the lib's document and lists it as identity-split", (t) => {
  const root = path.join(scratch(t), "ts-flow");
  copyFixture("ts-flow", root);
  fs.rmSync(path.join(root, "packages", "lib", "package.json"));
  const indexed = index(t, root, "base");
  assert.deepEqual(base(indexed), {
    status: "ok",
    skipped: [
      { file: "packages/lib/src/index.ts", code: "identity-split" },
      { file: "src/Badge.svelte", code: "unsupported-document" },
    ],
  });
  const documents = readStream(
    fs.readFileSync(path.join(indexed.out, "index.scip")),
  ).fields.flatMap((field) => (field.document ? [field.document.relativePath] : []));
  assert.ok(documents.includes("packages/lib/src/index.ts"));
});
