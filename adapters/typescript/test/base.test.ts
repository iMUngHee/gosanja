// The base layer: the configuration preflight, the indexer's process, and admission.

import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
import { create, toBinary } from "@bufbuild/protobuf";
import {
  DocumentSchema,
  IndexSchema,
  MetadataSchema,
  OccurrenceSchema,
  SymbolRole,
  ToolInfoSchema,
} from "@scip-code/scip";
import { readGraph } from "../src/project.ts";
import { readStream } from "../src/scip.ts";
import {
  copyFixture,
  FIXTURES,
  index,
  schemaErrors,
  scratch,
  stubIndexer,
  treeHash,
  writeTree,
} from "./support/world.ts";

const TSCONFIG = JSON.stringify({
  compilerOptions: { strict: true, allowJs: true },
  include: ["src"],
});

function project(
  t: Parameters<typeof scratch>[0],
  files: Record<string, string | Uint8Array>,
): string {
  const root = path.join(scratch(t), "root");
  writeTree(root, {
    "package.json": '{"name":"probe","version":"1.0.0"}',
    "tsconfig.json": TSCONFIG,
    ...files,
  });
  return root;
}

const base = (indexed: ReturnType<typeof index>) => indexed.result.layers.base!;

test("a project indexes with the pinned indexer, leaves its tree as it was and keeps only the protocol files", (t) => {
  const root = path.join(scratch(t), "ts-basic");
  copyFixture("ts-basic", root);
  const before = treeHash(root);
  const indexed = index(t, root, "base");
  assert.equal(indexed.status, 0, indexed.stderr);
  assert.deepEqual(schemaErrors("adapter-result.schema.json", indexed.result), []);
  assert.deepEqual(indexed.result, {
    contract: "0.6",
    layers: { base: { status: "ok" } },
    tools: [
      { name: "scip-typescript", version: "0.6.2" },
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
  const indexed = index(
    t,
    root,
    undefined,
    stubIndexer(recordDir, { index: path.join(FIXTURES, "ts-basic", "index.scip"), record }),
  );
  assert.equal(base(indexed).status, "ok", indexed.stderr);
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
  assert.deepEqual(seen.env, {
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
  });
  assert.equal(fs.existsSync(work), false, "the work directory is removed");
});

const preflight: [string, Record<string, string>, string, string?][] = [
  ["no tsconfig.json", { "src/a.ts": "export const a = 1;\n" }, "config-missing"],
  [
    "a root config that is not JSON",
    { "tsconfig.json": '{ "include": ["src"],', "src/a.ts": "" },
    "config-invalid",
  ],
  [
    "a root config with an unknown option",
    { "tsconfig.json": '{"compilerOptions":{"bogusOpt":true}}', "src/a.ts": "" },
    "config-invalid",
  ],
  [
    "a config that selects nothing",
    { "tsconfig.json": '{"include":["src"]}', "other/a.ts": "" },
    "config-empty",
  ],
  [
    "a referenced config that is not JSON",
    {
      "tsconfig.json": '{"include":["src"],"references":[{"path":"./sub"}]}',
      "src/a.ts": "export const a = 1;\n",
      "sub/tsconfig.json": '{ "include": ["x"],',
    },
    "config-invalid",
  ],
  [
    "a referenced project whose listed files are all missing",
    {
      "tsconfig.json": '{"include":["src"],"references":[{"path":"./sub"}]}',
      "src/a.ts": "export const a = 1;\n",
      "sub/tsconfig.json": '{"files":["gone.ts"]}',
    },
    "config-invalid",
  ],
  [
    "a reference outside the root",
    {
      "tsconfig.json": '{"include":["src"],"references":[{"path":"../elsewhere"}]}',
      "src/a.ts": "export const a = 1;\n",
    },
    "config-invalid",
  ],
  [
    "a configured file outside the root",
    { "tsconfig.json": '{"files":["../outside.ts"]}' },
    "config-invalid",
  ],
];

for (const [name, files, code] of preflight) {
  test(`the preflight refuses ${name} as ${code} before the indexer runs`, (t) => {
    const dir = scratch(t);
    const root = path.join(dir, "root");
    writeTree(root, files);
    writeTree(dir, { "outside.ts": "export const o = 1;\n" });
    const ran = path.join(dir, "ran.json");
    const indexed = index(t, root, undefined, stubIndexer(dir, { record: ran }));
    assert.equal(indexed.status, 0, indexed.stderr);
    assert.deepEqual(indexed.result.layers.base, { status: "failed", diagnostics: [{ code }] });
    assert.equal(fs.existsSync(ran), false, "the indexer ran");
    assert.deepEqual(fs.readdirSync(indexed.out), ["result.json"]);
  });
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

const failures: [string, { index?: string; exit?: number; write?: string }, string][] = [
  ["exits 1", { exit: 1 }, "indexer-failed"],
  ["exits 0 and writes nothing", {}, "index-unreadable"],
  ["writes bytes that are not an index", { write: "\u00ff\u00ff\u00ff" }, "index-invalid"],
];

for (const [name, behaviour, code] of failures) {
  test(`an indexer that ${name} fails the base as ${code}`, (t) => {
    const root = path.join(scratch(t), "ts-basic");
    copyFixture("ts-basic", root);
    const indexed = index(t, root, undefined, stubIndexer(scratch(t), behaviour));
    assert.deepEqual(base(indexed), { status: "failed", diagnostics: [{ code }] });
    assert.deepEqual(fs.readdirSync(indexed.out), ["result.json"]);
  });
}

function fabricated(
  dir: string,
  parts: { version?: string; documents?: { path: string; symbols: string[] }[] },
): string {
  const metadata = create(IndexSchema, {
    metadata: create(MetadataSchema, {
      toolInfo: create(ToolInfoSchema, {
        name: "scip-typescript",
        version: parts.version ?? "0.6.2",
      }),
    }),
  });
  const chunks = [toBinary(IndexSchema, metadata)];
  for (const document of parts.documents ?? []) {
    chunks.push(
      toBinary(
        IndexSchema,
        create(IndexSchema, {
          documents: [
            create(DocumentSchema, {
              relativePath: document.path,
              occurrences: document.symbols.map((symbol, line) =>
                create(OccurrenceSchema, {
                  symbol,
                  range: [line, 0, 1],
                  symbolRoles: SymbolRole.Definition,
                }),
              ),
            }),
          ],
        }),
      ),
    );
  }
  const file = path.join(dir, `index-${Math.random().toString(36).slice(2)}.scip`);
  fs.writeFileSync(file, Buffer.concat(chunks));
  return file;
}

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

for (const [name, symbol] of [
  ["a rooted package path", "scip-typescript npm /home/someone/pkg 1.0.0 `a.ts`/x()."],
  ["a file URI version", "scip-typescript npm pkg file:///home/someone/pkg `a.ts`/x()."],
  ["a drive", "scip-typescript npm C:\\pkg 1.0.0 `a.ts`/x()."],
  ["a home-relative path", "scip-typescript npm ~/pkg 1.0.0 `a.ts`/x()."],
] as const) {
  test(`a symbol with ${name} fails the base as identity-has-path`, (t) => {
    const root = path.join(scratch(t), "ts-basic");
    copyFixture("ts-basic", root);
    const dir = scratch(t);
    const given = fabricated(dir, {
      documents: [
        {
          path: "src/index.ts",
          symbols: ["scip-typescript npm ts-basic 1.0.0 src/`index.ts`/", symbol],
        },
      ],
    });
    const indexed = index(t, root, undefined, stubIndexer(dir, { index: given }));
    assert.deepEqual(base(indexed), {
      status: "failed",
      diagnostics: [{ code: "identity-has-path" }],
    });
  });
}

test("a package or version with an escaped space is still read as one field", (t) => {
  const root = path.join(scratch(t), "ts-basic");
  copyFixture("ts-basic", root);
  const dir = scratch(t);
  const given = fabricated(dir, {
    documents: [
      {
        path: "src/index.ts",
        symbols: [
          "scip-typescript npm ts-basic 1.0.0 src/`index.ts`/",
          "scip-typescript npm my  pkg 1.0.0 `a.ts`/x().",
        ],
      },
    ],
  });
  const indexed = index(t, root, undefined, stubIndexer(dir, { index: given }));
  assert.equal(base(indexed).status, "ok");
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

test("a Svelte document is dropped and listed, and the TypeScript beside it is kept", (t) => {
  const root = project(t, {
    "tsconfig.json": JSON.stringify({ include: ["src/**/*.ts", "src/**/*.svelte"] }),
    "src/main.ts": "export const main = 1;\n",
    "src/Badge.svelte":
      '<script lang="ts">export let label: string;</script>\n<span>{label}</span>\n',
  });
  const indexed = index(t, root);
  assert.deepEqual(base(indexed), {
    status: "ok",
    skipped: [{ file: "src/Badge.svelte", code: "unsupported-document" }],
  });
  const documents = readStream(
    fs.readFileSync(path.join(indexed.out, "index.scip")),
  ).fields.flatMap((field) => (field.document ? [field.document.relativePath] : []));
  assert.deepEqual(documents, ["src/main.ts"]);
});

test("configured files without a document are listed, as too large or as omitted", (t) => {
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

test("with --layers base nothing but the base is asked and answered", (t) => {
  const root = path.join(scratch(t), "ts-basic");
  copyFixture("ts-basic", root);
  const indexed = index(t, root, "base");
  assert.deepEqual(Object.keys(indexed.result.layers), ["base"]);
  assert.deepEqual(fs.readdirSync(indexed.out).sort(), ["index.scip", "result.json"]);
});

test("a configured file that leads out of the root through a link is left to the engine", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "root");
  writeTree(root, {
    "package.json": '{"name":"probe","version":"1.0.0"}',
    "tsconfig.json": TSCONFIG,
    "src/a.ts": "export const a = 1;\n",
  });
  writeTree(dir, { "outside/o.ts": "export const o = 2;\n" });
  fs.symlinkSync(path.join(dir, "outside", "o.ts"), path.join(root, "src", "link.ts"));
  const indexed = index(t, root);
  assert.deepEqual(base(indexed), { status: "ok" });
  const documents = readStream(fs.readFileSync(path.join(indexed.out, "index.scip")))
    .fields.flatMap((field) => (field.document ? [field.document.relativePath] : []))
    .sort();
  assert.deepEqual(documents, ["src/a.ts", "src/link.ts"]);
});

test("a project listing only files the compiler does not load is refused before the indexer", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "root");
  writeTree(root, { "tsconfig.json": '{"files":["a.js"]}', "a.js": "export const a = 1;\n" });
  const ran = path.join(dir, "ran.json");
  const indexed = index(t, root, undefined, stubIndexer(dir, { record: ran }));
  assert.deepEqual(base(indexed), { status: "failed", diagnostics: [{ code: "config-invalid" }] });
  assert.equal(fs.existsSync(ran), false);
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
