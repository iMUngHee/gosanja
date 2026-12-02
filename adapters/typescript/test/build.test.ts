// The build layer's keys and its defensive skip; ts-flow's targets are in flow.test.ts.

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
import { INDEXER_VERSION } from "../src/indexer.ts";
import { targetKey } from "../src/build.ts";
import {
  index,
  readJsonl,
  schemaErrors,
  scratch,
  stubIndexer,
  writeTree,
} from "./support/world.ts";

test("a target key escapes %, whitespace, control characters and the byte order mark", () => {
  assert.equal(targetKey("tsconfig.json"), "tsconfig:tsconfig.json");
  assert.equal(targetKey("my app/50%/tsconfig.json"), "tsconfig:my%20app/50%25/tsconfig.json");
  assert.equal(targetKey("a\tb\u0007c\uFEFFd\u3000e"), "tsconfig:a%09b%07c%EF%BB%BFd%E3%80%80e");
  for (const rel of ["my app/50%/tsconfig.json", "a\tb\u0007c\uFEFFd\u3000e", "ü/tsconfig.json"]) {
    assert.deepEqual(
      schemaErrors("build.schema.json", {
        row: "target",
        key: targetKey(rel),
        kind: "project",
        name: rel,
      }),
      [],
    );
  }
});

test("test marks follow the default test paths on the files the tsconfig includes", (t) => {
  const root = path.join(scratch(t), "root");
  const marked = [
    "__tests__/root.js",
    "src/__tests__/nested/helper.ts",
    "src/__tests__/x.js",
    "src/button.spec.jsx",
    "src/counter.test.js",
    "src/format.spec.cts",
    "src/math.test.mts",
    "src/module.test.mjs",
    "src/node.spec.cjs",
    "src/types.test.ts",
    "src/view.test.tsx",
  ];
  const ordinary = [
    "src/__tests__.ts",
    "src/__tests__-helpers/x.js",
    "src/contest.ts",
    "src/example.test.ts.js",
    "src/example.test/worker.ts",
    "src/format.Test.ts",
    "src/spec.ts",
    "src/spec/util.ts",
    "src/test.ts",
    "src/test-utils.ts",
    "src/test/util.ts",
  ];
  writeTree(root, {
    "package.json": '{"name":"probe","version":"1.0.0","type":"module"}',
    "tsconfig.json": JSON.stringify({
      compilerOptions: { allowJs: true, jsx: "preserve", module: "nodenext" },
      include: ["src", "__tests__"],
      exclude: ["src/excluded.test.ts"],
    }),
    "src/excluded.test.ts": "export {};\n",
    ...Object.fromEntries([...marked, ...ordinary].map((file) => [file, "// a module\n"])),
  });
  const indexed = index(t, root, "base,build");
  assert.deepEqual(indexed.result.layers.build, { status: "ok" });
  const files = readJsonl(path.join(indexed.out, "build.jsonl")).filter(
    (row) => row.row === "file",
  );
  assert.deepEqual(
    files.filter((row) => row.test === "file").map((row) => row.file),
    marked,
  );
  assert.deepEqual(
    files.filter((row) => row.test === undefined).map((row) => row.file),
    ordinary.sort(),
  );
});

test(
  "a target key longer than 1024 bytes fails only the build",
  {
    skip:
      process.platform === "darwin" &&
      "macOS refuses any path longer than 1024 bytes, so no file there has a longer key",
  },
  (t) => {
    const root = path.join(scratch(t), "root");
    const deep = `${"d".repeat(200)}/`.repeat(6);
    writeTree(root, {
      "package.json": '{"name":"probe","version":"1.0.0"}',
      "tsconfig.json": JSON.stringify({ include: ["src"], references: [{ path: `./${deep}` }] }),
      "src/a.ts": "export const a = 1;\n",
      [`${deep}package.json`]: '{"name":"deep","version":"1.0.0"}',
      [`${deep}tsconfig.json`]: JSON.stringify({ include: ["b.ts"] }),
      [`${deep}b.ts`]: "export const b = 2;\n",
    });
    const indexed = index(t, root);
    assert.deepEqual(indexed.result.layers.build, {
      status: "failed",
      diagnostics: [{ code: "target-key-invalid" }],
    });
    assert.equal(indexed.result.layers.base!.status, "ok");
    assert.equal(indexed.result.layers.syntax!.status, "ok");
    assert.equal(fs.existsSync(path.join(indexed.out, "build.jsonl")), false);
  },
);

test("every row of a project with a reference is valid", (t) => {
  const short = path.join(scratch(t), "root");
  writeTree(short, {
    "package.json": '{"name":"probe","version":"1.0.0"}',
    "tsconfig.json": JSON.stringify({ include: ["src"], references: [{ path: "./lib" }] }),
    "src/a.ts": "export const a = 1;\n",
    "lib/package.json": '{"name":"lib","version":"1.0.0"}',
    "lib/tsconfig.json": JSON.stringify({ include: ["b.ts"] }),
    "lib/b.ts": "export const b = 2;\n",
  });
  const ok = index(t, short);
  assert.deepEqual(ok.result.layers.build, { status: "ok" });
  const rows = readJsonl(path.join(ok.out, "build.jsonl"));
  for (const row of rows)
    assert.deepEqual(schemaErrors("build.schema.json", row), [], JSON.stringify(row));
  assert.deepEqual(rows, [
    {
      row: "target",
      key: "tsconfig:lib/tsconfig.json",
      kind: "project",
      name: "lib/tsconfig.json",
    },
    { row: "target", key: "tsconfig:tsconfig.json", kind: "project", name: "tsconfig.json" },
    { row: "file", file: "lib/b.ts", targets: ["tsconfig:lib/tsconfig.json"] },
    { row: "file", file: "src/a.ts", targets: ["tsconfig:tsconfig.json"] },
  ]);
});

test("a document no project configures gets a target-unknown skip and keeps any test mark", (t) => {
  const root = path.join(scratch(t), "root");
  writeTree(root, {
    "package.json": '{"name":"probe","version":"1.0.0"}',
    "tsconfig.json": JSON.stringify({ include: ["src"] }),
    "src/a.ts": "export const a = 1;\n",
    "other/b.ts": "export const b = 2;\n",
    "other/c.test.ts": "export const c = 3;\n",
  });
  const dir = scratch(t);
  const document = (relativePath: string, symbol: string) =>
    create(DocumentSchema, {
      relativePath,
      occurrences: [
        create(OccurrenceSchema, { symbol, range: [0, 0, 0], symbolRoles: SymbolRole.Definition }),
      ],
    });
  const stream = [
    create(IndexSchema, {
      metadata: create(MetadataSchema, {
        toolInfo: create(ToolInfoSchema, { name: "scip-typescript", version: INDEXER_VERSION }),
      }),
    }),
    create(IndexSchema, {
      documents: [
        document("src/a.ts", "scip-typescript npm probe 1.0.0 src/`a.ts`/"),
        document("other/b.ts", "scip-typescript npm probe 1.0.0 other/`b.ts`/"),
        document("other/c.test.ts", "scip-typescript npm probe 1.0.0 other/`c.test.ts`/"),
      ],
    }),
  ];
  const file = path.join(dir, "index.scip");
  fs.writeFileSync(file, Buffer.concat(stream.map((part) => toBinary(IndexSchema, part))));
  const indexed = index(t, root, "base,build", stubIndexer(dir, { index: file }));
  assert.deepEqual(indexed.result.layers.build, {
    status: "ok",
    skipped: [
      { file: "other/b.ts", code: "target-unknown" },
      { file: "other/c.test.ts", code: "target-unknown" },
    ],
  });
  const files = readJsonl(path.join(indexed.out, "build.jsonl")).filter(
    (row) => row.row === "file",
  );
  assert.deepEqual(files, [
    { row: "file", file: "other/c.test.ts", test: "file" },
    { row: "file", file: "src/a.ts", targets: ["tsconfig:tsconfig.json"] },
  ]);
});
