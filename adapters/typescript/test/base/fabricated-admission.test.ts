import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
import { create, toBinary } from "@bufbuild/protobuf";
import { DocumentSchema, IndexSchema, OccurrenceSchema, SymbolRole } from "@scip-code/scip";
import { copyFixture, index, scratch, stubIndexer } from "../support/world.ts";
import { project, base } from "./support.ts";
import { fabricated, MODULE } from "./scip-fixture.ts";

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
