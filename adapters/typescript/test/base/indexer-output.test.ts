import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
import { copyFixture, FIXTURES, index, scratch, stubIndexer } from "../support/world.ts";
import { base } from "./support.ts";
import { fabricated, MODULE } from "./scip-fixture.ts";

test("an index the adapter drops nothing from is published byte for byte", (t) => {
  const root = path.join(scratch(t), "ts-basic");
  copyFixture("ts-basic", root);
  const given = path.join(FIXTURES, "ts-basic", "index.scip");
  const indexed = index(t, root, undefined, stubIndexer(scratch(t), { index: given }));
  assert.equal(base(indexed).status, "ok", indexed.stderr);
  assert.deepEqual(fs.readFileSync(path.join(indexed.out, "index.scip")), fs.readFileSync(given));
});

test("the indexer runs in the root with an environment of the adapter's own under --out", (t) => {
  const root = path.join(scratch(t), "ts-basic");
  copyFixture("ts-basic", root);
  const recordDir = scratch(t);
  const record = path.join(recordDir, "record.json");
  const indexer = stubIndexer(recordDir, {
    index: path.join(FIXTURES, "ts-basic", "index.scip"),
    record,
  });
  for (const layers of ["base", "base,syntax"]) {
    const indexed = index(t, root, layers, indexer);
    assert.equal(base(indexed).status, "ok", indexed.stderr);
    assert.equal(indexed.stderr, "");
    const seen = JSON.parse(fs.readFileSync(record, "utf8")) as {
      argv: string[];
      cwd: string;
      env: Record<string, string>;
    };
    assert.equal(seen.cwd, root);
    const work = path.join(indexed.out, "work");
    assert.deepEqual(seen.argv, [
      "index",
      "--no-progress-bar",
      "--max-file-byte-size",
      "1mb",
      "--output",
      path.join(work, "index.scip"),
    ]);
    // macOS adds __CF_USER_TEXT_ENCODING to every process, even one started with no environment.
    const { __CF_USER_TEXT_ENCODING: _, ...env } = seen.env;
    assert.deepEqual(process.platform === "darwin" ? env : seen.env, {
      LANG: "C",
      LC_ALL: "C",
      TZ: "UTC",
      HOME: path.join(work, "home"),
      TMPDIR: path.join(work, "tmp"),
      TMP: path.join(work, "tmp"),
      TEMP: path.join(work, "tmp"),
      XDG_CACHE_HOME: path.join(work, "cache"),
      XDG_CONFIG_HOME: path.join(work, "config"),
      XDG_DATA_HOME: path.join(work, "data"),
      XDG_STATE_HOME: path.join(work, "state"),
      XDG_RUNTIME_DIR: path.join(work, "runtime"),
      GOSANJA_UNRESOLVED_MODULES: path.join(work, "unresolved-modules.json"),
      ...(layers === "base,syntax"
        ? { GOSANJA_RENDER_VALUES: path.join(work, "render-values.json") }
        : {}),
    });
    assert.equal(fs.existsSync(work), false, "the work directory is removed");
  }
});

test("unreadable observations preserve base and report the lost evidence", (t) => {
  const root = path.join(scratch(t), "ts-basic");
  copyFixture("ts-basic", root);
  fs.writeFileSync(path.join(root, "src", "Page.svelte"), "<p>text</p>\n");
  fs.writeFileSync(path.join(root, "tsconfig.json"), JSON.stringify({ include: ["src"] }));
  const indexer = path.join(scratch(t), "broken-observer.mjs");
  const given = path.join(FIXTURES, "ts-basic", "index.scip");
  fs.writeFileSync(
    indexer,
    `
    import * as fs from "node:fs";
    fs.copyFileSync(${JSON.stringify(given)}, process.argv.at(-1));
    process.on("exit", () => {
      fs.writeFileSync(process.env.GOSANJA_RENDER_VALUES, "broken");
      fs.writeFileSync(process.env.GOSANJA_UNRESOLVED_MODULES, "broken");
      fs.writeFileSync(process.env.GOSANJA_COMPONENTS, "broken");
    });
  `,
  );
  const indexed = index(t, root, "base,syntax", indexer);
  assert.equal(base(indexed).status, "ok", indexed.stderr);
  assert.deepEqual(base(indexed).diagnostics, [
    { code: "component-report-unavailable" },
    { code: "module-resolution-unavailable" },
  ]);
  // The component is still known to have no document.
  assert.deepEqual(base(indexed).skipped, [
    { file: "src/Page.svelte", code: "configured-source-omitted" },
  ]);
  assert.throws(() => fs.readFileSync(path.join(indexed.out, "syntax.jsonl")), { code: "ENOENT" });
  assert.deepEqual(indexed.result.layers.syntax, {
    status: "failed",
    diagnostics: [{ code: "adapter-invariant" }],
  });
  assert.match(indexed.stderr, /render values could not be read/);
  assert.deepEqual(fs.readFileSync(path.join(indexed.out, "index.scip")), fs.readFileSync(given));
});

const failures: [
  string,
  { index?: string; exit?: number; write?: string; directory?: boolean },
  string,
  RegExp,
][] = [
  ["exits 1", { exit: 1 }, "indexer-failed", /the indexer ended with status 1/],
  ["exits 0 and writes nothing", {}, "index-unreadable", /^$/],
  ["writes a directory where the index belongs", { directory: true }, "index-unreadable", /^$/],
  [
    "writes bytes that are not an index",
    { write: "\u00ff\u00ff\u00ff" },
    "index-invalid",
    /the index does not decode/,
  ],
];

for (const [name, behaviour, code, message] of failures) {
  test(`an indexer that ${name} fails the base as ${code}`, (t) => {
    const root = path.join(scratch(t), "ts-basic");
    copyFixture("ts-basic", root);
    const indexed = index(t, root, undefined, stubIndexer(scratch(t), behaviour));
    assert.deepEqual(base(indexed), { status: "failed", diagnostics: [{ code }] });
    for (const layer of ["syntax", "build"]) {
      assert.deepEqual(
        indexed.result.layers[layer],
        { status: "failed", diagnostics: [{ code: "base-failed" }] },
        layer,
      );
    }
    assert.match(indexed.stderr, message);
    assert.deepEqual(fs.readdirSync(indexed.out), ["result.json"]);
  });
}

test("an indexer that leaves a link where the index belongs fails the base as index-unreadable", (t) => {
  const root = path.join(scratch(t), "ts-basic");
  copyFixture("ts-basic", root);
  const dir = scratch(t);
  const given = fabricated(dir, { documents: [{ path: "src/index.ts", symbols: [MODULE] }] });
  const indexed = index(t, root, undefined, stubIndexer(dir, { link: given }));
  assert.deepEqual(base(indexed), {
    status: "failed",
    diagnostics: [{ code: "index-unreadable" }],
  });
});

test("an index with metadata alone fails the base as index-empty", (t) => {
  const root = path.join(scratch(t), "ts-basic");
  copyFixture("ts-basic", root);
  const dir = scratch(t);
  const indexed = index(t, root, undefined, stubIndexer(dir, { index: fabricated(dir, {}) }));
  assert.deepEqual(base(indexed), { status: "failed", diagnostics: [{ code: "index-empty" }] });
});

test("an index from another indexer version fails the base as index-invalid", (t) => {
  const root = path.join(scratch(t), "ts-basic");
  copyFixture("ts-basic", root);
  const dir = scratch(t);
  const given = fabricated(dir, {
    version: "0.6.1",
    documents: [
      { path: "src/index.ts", symbols: ["scip-typescript npm ts-basic 1.0.0 src/`index.ts`/"] },
    ],
  });
  const indexed = index(t, root, undefined, stubIndexer(dir, { index: given }));
  assert.deepEqual(base(indexed), { status: "failed", diagnostics: [{ code: "index-invalid" }] });
});

for (const [name, parts, code] of [
  [
    "no metadata",
    { metadata: 0, documents: [{ path: "src/index.ts", symbols: [MODULE] }] },
    "index-invalid",
  ],
  [
    "metadata that names no tool",
    { tool: null, documents: [{ path: "src/index.ts", symbols: [MODULE] }] },
    "index-invalid",
  ],
  [
    "metadata that names another tool of the same version",
    { tool: "scip-javascript", documents: [{ path: "src/index.ts", symbols: [MODULE] }] },
    "index-invalid",
  ],
  [
    "two metadata records",
    { metadata: 2, documents: [{ path: "src/index.ts", symbols: [MODULE] }] },
    "index-invalid",
  ],
  [
    "an external symbol with a rooted package path",
    {
      documents: [{ path: "src/index.ts", symbols: [MODULE] }],
      externals: ["scip-typescript npm /home/someone/pkg 1.0.0 `a.ts`/x()."],
    },
    "identity-has-path",
  ],
] as const) {
  test(`an index with ${name} fails the base as ${code}`, (t) => {
    const root = path.join(scratch(t), "ts-basic");
    copyFixture("ts-basic", root);
    const dir = scratch(t);
    const given = fabricated(dir, parts);
    const indexed = index(t, root, undefined, stubIndexer(dir, { index: given }));
    assert.deepEqual(base(indexed), { status: "failed", diagnostics: [{ code }] });
  });
}
