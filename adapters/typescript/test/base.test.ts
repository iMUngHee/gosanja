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
  SymbolInformationSchema,
  SymbolRole,
  ToolInfoSchema,
} from "@scip-code/scip";
import { INDEXER_VERSION } from "../src/indexer.ts";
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
    contract: "0.7",
    layers: { base: { status: "ok" } },
    tools: [
      { name: "scip-typescript", version: "0.6.2+gosanja.9" },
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
    });
  `,
  );
  const indexed = index(t, root, "base,syntax", indexer);
  assert.equal(base(indexed).status, "ok", indexed.stderr);
  assert.deepEqual(base(indexed).diagnostics, [{ code: "module-resolution-unavailable" }]);
  assert.throws(() => fs.readFileSync(path.join(indexed.out, "syntax.jsonl")), { code: "ENOENT" });
  assert.deepEqual(indexed.result.layers.syntax, {
    status: "failed",
    diagnostics: [{ code: "adapter-invariant" }],
  });
  assert.match(indexed.stderr, /render values could not be read/);
  assert.deepEqual(fs.readFileSync(path.join(indexed.out, "index.scip")), fs.readFileSync(given));
});

const preflight: [string, Record<string, string>, string, RegExp][] = [
  [
    "no tsconfig.json",
    { "src/a.ts": "export const a = 1;\n" },
    "config-missing",
    /no tsconfig.json in /,
  ],
  [
    "a root tsconfig.json that is a directory",
    { "tsconfig.json/a.ts": "", "src/a.ts": "export const a = 1;\n" },
    "config-invalid",
    /tsconfig.json is not a file inside the root/,
  ],
  [
    "a root config that is not JSON",
    { "tsconfig.json": '{ "include": ["src"],', "src/a.ts": "" },
    "config-invalid",
    /^gosanja-adapter-typescript: tsconfig.json: /m,
  ],
  [
    "a root config with an unknown option",
    { "tsconfig.json": '{"compilerOptions":{"bogusOpt":true}}', "src/a.ts": "" },
    "config-invalid",
    /tsconfig.json: Unknown compiler option 'bogusOpt'/,
  ],
  [
    "a config that selects nothing",
    { "tsconfig.json": '{"include":["src"]}', "other/a.ts": "" },
    "config-empty",
    /the configuration graph selects no file/,
  ],
  [
    "a referenced config that is not JSON",
    {
      "tsconfig.json": '{"include":["src"],"references":[{"path":"./sub"}]}',
      "src/a.ts": "export const a = 1;\n",
      "sub/tsconfig.json": '{ "include": ["x"],',
    },
    "config-invalid",
    /sub\/tsconfig.json: /,
  ],
  [
    "a referenced project whose listed files are all missing",
    {
      "tsconfig.json": '{"include":["src"],"references":[{"path":"./sub"}]}',
      "src/a.ts": "export const a = 1;\n",
      "sub/tsconfig.json": '{"files":["gone.ts"]}',
    },
    "config-invalid",
    /sub\/tsconfig.json lists no file the compiler can load/,
  ],
  [
    "a tsconfig.json with compilerOptions that lists only JavaScript without allowJs",
    { "tsconfig.json": '{"compilerOptions":{},"files":["a.js"]}', "a.js": "export const a = 1;\n" },
    "config-invalid",
    /tsconfig.json lists no file the compiler can load/,
  ],
  [
    "a project with resolveJsonModule that lists only a text file",
    {
      "tsconfig.json": '{"compilerOptions":{"resolveJsonModule":true},"files":["a.txt"]}',
      "a.txt": "x\n",
    },
    "config-invalid",
    /tsconfig.json lists no file the compiler can load/,
  ],
  [
    "a project with allowJs that lists only JSON without resolveJsonModule",
    {
      "tsconfig.json": '{"compilerOptions":{"allowJs":true},"files":["a.json"]}',
      "a.json": "{}\n",
    },
    "config-invalid",
    /tsconfig.json lists no file the compiler can load/,
  ],
  [
    "a referenced jsconfig.json without compilerOptions that lists only JavaScript",
    {
      "tsconfig.json": '{"files":["a.ts"],"references":[{"path":"./js/jsconfig.json"}]}',
      "a.ts": "export const a = 1;\n",
      "js/jsconfig.json": '{"files":["j.js"]}',
      "js/j.js": "export const j = 1;\n",
    },
    "config-invalid",
    /js\/jsconfig.json lists no file the compiler can load/,
  ],
  [
    "a project that lists only JSON without resolveJsonModule",
    { "tsconfig.json": '{"files":["a.json"]}', "a.json": "{}\n" },
    "config-invalid",
    /tsconfig.json lists no file the compiler can load/,
  ],
  [
    "a reference outside the root",
    {
      "tsconfig.json": '{"include":["src"],"references":[{"path":"../elsewhere"}]}',
      "src/a.ts": "export const a = 1;\n",
    },
    "config-invalid",
    /elsewhere lies outside the root/,
  ],
  [
    "a configured file outside the root",
    { "tsconfig.json": '{"files":["../outside.ts"]}' },
    "config-invalid",
    /tsconfig.json selects .*outside.ts, outside the root/,
  ],
];

for (const [name, files, code, message] of preflight) {
  test(`the preflight refuses ${name} as ${code} before the indexer runs`, (t) => {
    const dir = scratch(t);
    const root = path.join(dir, "root");
    writeTree(root, files);
    writeTree(dir, { "outside.ts": "export const o = 1;\n" });
    const ran = path.join(dir, "ran.json");
    const indexed = index(t, root, undefined, stubIndexer(dir, { record: ran }));
    assert.equal(indexed.status, 0, indexed.stderr);
    assert.deepEqual(indexed.result.layers.base, { status: "failed", diagnostics: [{ code }] });
    assert.equal(indexed.result.tools, undefined, "a refused graph names no tool");
    assert.match(indexed.stderr, message);
    assert.equal(fs.existsSync(ran), false, "the indexer ran");
    assert.deepEqual(fs.readdirSync(indexed.out), ["result.json"]);
  });
}

test("the preflight refuses a root config or a reference that a link leads out of the root", (t) => {
  for (const [name, link, files] of [
    ["root", "tsconfig.json", { "a.ts": "export const a = 1;\n" }],
    [
      "reference",
      "inner",
      { "tsconfig.json": '{"files":["a.ts"],"references":[{"path":"./inner"}]}', "a.ts": "" },
    ],
  ] as const) {
    const dir = scratch(t);
    const root = path.join(dir, "root");
    writeTree(root, files);
    writeTree(dir, {
      "real.json": '{"files":["a.ts"]}',
      "elsewhere/tsconfig.json": '{"files":["e.ts"]}',
      "elsewhere/e.ts": "export const e = 1;\n",
    });
    fs.symlinkSync(
      name === "root" ? path.join(dir, "real.json") : path.join(dir, "elsewhere"),
      path.join(root, link),
    );
    const ran = path.join(dir, "ran.json");
    const indexed = index(t, root, undefined, stubIndexer(dir, { record: ran }));
    assert.deepEqual(
      base(indexed),
      { status: "failed", diagnostics: [{ code: "config-invalid" }] },
      name,
    );
    assert.match(indexed.stderr, /is not a file inside the root|lies outside the root/, name);
    assert.equal(fs.existsSync(ran), false, name);
  }
});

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

function fabricated(
  dir: string,
  parts: {
    /** The tool the metadata names, scip-typescript by default; null for none. */
    tool?: string | null;
    version?: string;
    /** How many metadata records the stream holds, one by default. */
    metadata?: number;
    documents?: readonly { readonly path: string; readonly symbols: readonly string[] }[];
    externals?: readonly string[];
  },
): string {
  const metadata = create(IndexSchema, {
    metadata:
      parts.tool === null
        ? create(MetadataSchema, {})
        : create(MetadataSchema, {
            toolInfo: create(ToolInfoSchema, {
              name: parts.tool ?? "scip-typescript",
              version: parts.version ?? INDEXER_VERSION,
            }),
          }),
  });
  const chunks: Uint8Array[] = [];
  for (let i = 0; i < (parts.metadata ?? 1); i++) chunks.push(toBinary(IndexSchema, metadata));
  if (parts.externals !== undefined) {
    chunks.push(
      toBinary(
        IndexSchema,
        create(IndexSchema, {
          externalSymbols: parts.externals.map((symbol) =>
            create(SymbolInformationSchema, { symbol }),
          ),
        }),
      ),
    );
  }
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
  [
    "a file URI version after a package name with a space",
    "scip-typescript npm my  pkg file:///x `a.ts`/x().",
  ],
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

const MODULE = "scip-typescript npm ts-basic 1.0.0 src/`index.ts`/";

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

for (const [name, symbol] of [
  ["a scoped package name", "scip-typescript npm @scope/pkg 1.0.0 `a.ts`/x()."],
  ["a drive-like text after an escaped space", "scip-typescript npm a  ~/b 1.0.0 `a.ts`/x()."],
  ["a local whose text looks like a path", "local /home/someone"],
] as const) {
  test(`a symbol with ${name} names no place on the machine`, (t) => {
    const root = path.join(scratch(t), "ts-basic");
    copyFixture("ts-basic", root);
    const dir = scratch(t);
    const given = fabricated(dir, {
      documents: [{ path: "src/index.ts", symbols: [MODULE, symbol] }],
      externals: [symbol],
    });
    const indexed = index(t, root, undefined, stubIndexer(dir, { index: given }));
    assert.deepEqual(base(indexed), { status: "ok" });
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

test("a configured file the indexer wrote no document for is listed as omitted", (t) => {
  const root = path.join(scratch(t), "ts-basic");
  copyFixture("ts-basic", root);
  fs.writeFileSync(path.join(root, "src", "extra.ts"), "export const extra = 1;\n");
  const dir = scratch(t);
  const given = fabricated(dir, {
    documents: [
      { path: "src/index.ts", symbols: ["scip-typescript npm ts-basic 1.0.0 src/`index.ts`/"] },
    ],
  });
  const indexed = index(t, root, undefined, stubIndexer(dir, { index: given }));
  assert.deepEqual(base(indexed), {
    status: "ok",
    skipped: [{ file: "src/extra.ts", code: "configured-source-omitted" }],
  });
});

for (const [name, document] of [
  ["a parent segment", "../outside.ts"],
  ["a backslash", "src\\index.ts"],
  ["a dot segment", "src/./index.ts"],
  ["no file in the root", "src/missing.ts"],
] as const) {
  test(`a document path with ${name} fails the base as index-invalid-document`, (t) => {
    const root = path.join(scratch(t), "ts-basic");
    copyFixture("ts-basic", root);
    const dir = scratch(t);
    const given = fabricated(dir, {
      documents: [
        { path: "src/index.ts", symbols: ["scip-typescript npm ts-basic 1.0.0 src/`index.ts`/"] },
        { path: document, symbols: [] },
      ],
    });
    const indexed = index(t, root, undefined, stubIndexer(dir, { index: given }));
    assert.deepEqual(base(indexed), {
      status: "failed",
      diagnostics: [{ code: "index-invalid-document" }],
    });
    assert.deepEqual(fs.readdirSync(indexed.out), ["result.json"]);
  });
}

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

test("the module is the definition of the file's own symbol at [0, 0, 0], and nothing else", (t) => {
  const root = path.join(scratch(t), "ts-basic");
  copyFixture("ts-basic", root);
  const dir = scratch(t);
  const other = "scip-typescript npm other 1.0.0 src/`index.ts`/";
  const D = SymbolRole.Definition;
  // Each occurrence before the module's own misses one of its marks; were it taken for the
  // module, its symbol would differ from the file's and the file would be listed as split.
  const occurrences = [
    { symbol: other, range: [0, 0, 0], symbolRoles: 0 },
    { symbol: other, range: [0, 0, 0, 0], symbolRoles: D },
    { symbol: other, range: [0, 0, 1], symbolRoles: D },
    { symbol: other, range: [0, 1, 0], symbolRoles: D },
    { symbol: `${other}x.`, range: [0, 0, 0], symbolRoles: D },
    { symbol: MODULE, range: [0, 0, 0], symbolRoles: D },
  ];
  const file = path.join(dir, "index.scip");
  fs.writeFileSync(
    file,
    Buffer.concat([
      fs.readFileSync(fabricated(dir, {})),
      toBinary(
        IndexSchema,
        create(IndexSchema, {
          documents: [
            create(DocumentSchema, {
              relativePath: "src/index.ts",
              occurrences: occurrences.map((occurrence) => create(OccurrenceSchema, occurrence)),
            }),
          ],
        }),
      ),
    ]),
  );
  const indexed = index(t, root, "base", stubIndexer(dir, { index: file }));
  assert.deepEqual(base(indexed), { status: "ok" });
});

test("a configured file the indexer omits is too large only past 1,000,000 bytes after a byte order mark", (t) => {
  const BOM = "\uFEFF";
  const sized = (bytes: number) => `//${"x".repeat(bytes - 2)}`;
  const root = project(t, {
    "src/a.ts": "export const a = 1;\n",
    "src/at-limit.ts": sized(1_000_000),
    "src/over.ts": sized(1_000_001),
    "src/bom-at-limit.ts": BOM + sized(1_000_000),
    "src/bom-under.ts": BOM + sized(999_998),
    "src/bom-over.ts": BOM + sized(1_000_001),
    // Over the limit, and beginning with only a part of a byte order mark.
    ...Object.fromEntries(
      [
        [0x61, 0x62, 0xbf],
        [0x61, 0xbb, 0xbf],
        [0xef, 0x61, 0xbf],
        [0xef, 0xbb, 0x61],
      ].map((start, i) => [
        `src/part-${i}.ts`,
        Buffer.concat([Buffer.from(start), Buffer.from(sized(999_998))]),
      ]),
    ),
  });
  const dir = scratch(t);
  const given = fabricated(dir, {
    documents: [{ path: "src/a.ts", symbols: ["scip-typescript npm probe 1.0.0 src/`a.ts`/"] }],
  });
  const indexed = index(t, root, "base", stubIndexer(dir, { index: given }));
  assert.deepEqual(base(indexed), {
    status: "ok",
    skipped: [
      { file: "src/at-limit.ts", code: "configured-source-omitted" },
      { file: "src/bom-at-limit.ts", code: "configured-source-omitted" },
      { file: "src/bom-over.ts", code: "source-too-large" },
      { file: "src/bom-under.ts", code: "configured-source-omitted" },
      { file: "src/over.ts", code: "source-too-large" },
      { file: "src/part-0.ts", code: "source-too-large" },
      { file: "src/part-1.ts", code: "source-too-large" },
      { file: "src/part-2.ts", code: "source-too-large" },
      { file: "src/part-3.ts", code: "source-too-large" },
    ],
  });
});

test("a configured Svelte file the indexer omits is listed, and a listed file that does not exist or has a control character in its name is not", (t) => {
  const root = project(t, {
    "src/a\tb.ts": "export const tab = 1;\n",
    "tsconfig.json": JSON.stringify({
      files: ["src/a.ts", "src/missing.ts", "src/a\tb.ts"],
      include: ["src/**/*.svelte"],
    }),
    "src/a.ts": "export const a = 1;\n",
    "src/B.svelte": '<script lang="ts">export let x: number;</script>\n',
  });
  const dir = scratch(t);
  const given = fabricated(dir, {
    documents: [{ path: "src/a.ts", symbols: ["scip-typescript npm probe 1.0.0 src/`a.ts`/"] }],
  });
  const indexed = index(t, root, "base", stubIndexer(dir, { index: given }));
  assert.deepEqual(base(indexed), {
    status: "ok",
    skipped: [{ file: "src/B.svelte", code: "configured-source-omitted" }],
  });
});
