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

test("every row of a project with a reference is valid, and a target key longer than 1024 bytes fails only the build", (t) => {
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

test("a document no project configures gets no file row and a target-unknown skip", (t) => {
  const root = path.join(scratch(t), "root");
  writeTree(root, {
    "package.json": '{"name":"probe","version":"1.0.0"}',
    "tsconfig.json": JSON.stringify({ include: ["src"] }),
    "src/a.ts": "export const a = 1;\n",
    "other/b.ts": "export const b = 2;\n",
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
        toolInfo: create(ToolInfoSchema, { name: "scip-typescript", version: "0.6.2" }),
      }),
    }),
    create(IndexSchema, {
      documents: [
        document("src/a.ts", "scip-typescript npm probe 1.0.0 src/`a.ts`/"),
        document("other/b.ts", "scip-typescript npm probe 1.0.0 other/`b.ts`/"),
      ],
    }),
  ];
  const file = path.join(dir, "index.scip");
  fs.writeFileSync(file, Buffer.concat(stream.map((part) => toBinary(IndexSchema, part))));
  const indexed = index(t, root, "base,build", stubIndexer(dir, { index: file }));
  assert.deepEqual(indexed.result.layers.build, {
    status: "ok",
    skipped: [{ file: "other/b.ts", code: "target-unknown" }],
  });
  const files = readJsonl(path.join(indexed.out, "build.jsonl")).filter(
    (row) => row.row === "file",
  );
  assert.deepEqual(files, [{ row: "file", file: "src/a.ts", targets: ["tsconfig:tsconfig.json"] }]);
});
