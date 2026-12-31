import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
import { readStream } from "../../src/scip.ts";
import { index, schemaErrors, scratch, writeTree } from "../support/world.ts";
import { TSCONFIG, project, base } from "./support.ts";

test("a document whose name has a control character is dropped and listed, and the others kept", (t) => {
  const root = project(t, {
    "src/a.ts": "export const a = 1;\n",
    "src/a\tb.ts": "export const tab = 1;\n",
  });
  const indexed = index(t, root);
  assert.deepEqual(base(indexed), {
    status: "ok",
    skipped: [{ file: "src/a\tb.ts", code: "path-unsupported" }],
  });
  assert.deepEqual(schemaErrors("adapter-result.schema.json", indexed.result), []);
  const documents = readStream(
    fs.readFileSync(path.join(indexed.out, "index.scip")),
  ).fields.flatMap((field) => (field.document ? [field.document.relativePath] : []));
  assert.deepEqual(documents, ["src/a.ts"]);
});

test("documents TypeScript and the engine would count differently are dropped and listed", (t) => {
  const root = project(t, {
    "src/ok.ts": "export const ok = 1;\n",
    "src/bom.ts": "\uFEFFexport const bom = 1;\n",
    "src/cr.ts": "export const a = 1;\rexport const b = 2;\n",
    "src/ls.ts": "export const a = 1;\u2028export const b = 2;\n",
    "src/ps.ts": "export const a = 1;\u2029export const b = 2;\n",
    "src/latin.ts": Buffer.from([
      ...Buffer.from("export const s = '"),
      0xe9,
      ...Buffer.from("';\n"),
    ]),
    "src/crlf.ts": "export const a = 1;\r\nexport const b = 2;\r\n",
  });
  const indexed = index(t, root);
  assert.deepEqual(base(indexed), {
    status: "ok",
    skipped: [
      { file: "src/bom.ts", code: "source-unsupported" },
      { file: "src/cr.ts", code: "source-unsupported" },
      { file: "src/latin.ts", code: "source-not-utf8" },
      { file: "src/ls.ts", code: "source-unsupported" },
      { file: "src/ps.ts", code: "source-unsupported" },
    ],
  });
  const documents = readStream(fs.readFileSync(path.join(indexed.out, "index.scip")))
    .fields.flatMap((field) => (field.document ? [field.document.relativePath] : []))
    .sort();
  assert.deepEqual(documents, ["src/crlf.ts", "src/ok.ts"]);
});

test("a document of a language the adapter does not read is dropped and listed", (t) => {
  // The compiler loads any named file once a component is among them.
  const root = project(t, {
    "tsconfig.json": JSON.stringify({ files: ["src/main.ts", "src/A.svelte", "src/b.vue"] }),
    "src/main.ts": "export const main = 1;\n",
    "src/A.svelte": "<p>text</p>\n",
    "src/b.vue": "export const b = 1;\n",
  });
  const indexed = index(t, root);
  assert.deepEqual(base(indexed), {
    status: "ok",
    skipped: [{ file: "src/b.vue", code: "unsupported-document" }],
  });
  const documents = readStream(
    fs.readFileSync(path.join(indexed.out, "index.scip")),
  ).fields.flatMap((field) => (field.document ? [field.document.relativePath] : []));
  assert.deepEqual(documents, ["src/main.ts", "src/A.svelte"]);
});

test("a configured file over the size limit is listed as too large, and one at the limit with a byte order mark as unsupported", (t) => {
  const big = `export const big = "${"x".repeat(1_000_001)}";\n`;
  const root = project(t, {
    "tsconfig.json": JSON.stringify({ files: ["src/a.ts", "src/big.ts", "src/edge.ts"] }),
    "src/a.ts": "export const a = 1;\n",
    "src/big.ts": big,
    // Exactly 1,000,000 bytes after a byte order mark: not too large for the indexer, so the
    // adapter drops it for its mark, not for its size.
    "src/edge.ts": `\uFEFF${"/".repeat(2)}${"x".repeat(1_000_000 - 3)}\n`,
  });
  const indexed = index(t, root);
  assert.deepEqual(base(indexed), {
    status: "ok",
    skipped: [
      { file: "src/big.ts", code: "source-too-large" },
      { file: "src/edge.ts", code: "source-unsupported" },
    ],
  });
});

test("a configured file that leads out of the root through a link is left to the engine", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "root");
  writeTree(root, {
    "package.json": '{"name":"probe","version":"1.0.0"}',
    "tsconfig.json": TSCONFIG,
    "src/a.ts": "export const a = 1;\n",
  });
  // A lone carriage return would drop the file were the adapter to read it.
  writeTree(dir, { "outside/o.ts": "export const o = 2;\rexport const p = 3;\n" });
  fs.symlinkSync(path.join(dir, "outside", "o.ts"), path.join(root, "src", "link.ts"));
  const indexed = index(t, root);
  assert.deepEqual(base(indexed), { status: "ok" });
  const documents = readStream(fs.readFileSync(path.join(indexed.out, "index.scip")))
    .fields.flatMap((field) => (field.document ? [field.document.relativePath] : []))
    .sort();
  assert.deepEqual(documents, ["src/a.ts", "src/link.ts"]);
});
