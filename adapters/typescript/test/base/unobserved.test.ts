import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
import { index } from "../support/world.ts";
import { project, base } from "./support.ts";

test("only unaccounted source names in the selected packages are listed", (t) => {
  const root = project(t, {
    "tsconfig.json": JSON.stringify({
      compilerOptions: { outDir: "out", allowJs: true },
      include: ["src"],
      references: [{ path: "./lib" }],
    }),
    "src/main.ts": "export const n = 0;",
    "a.ts": "",
    "z.cjs": "",
    "unused.d.ts": "",
    ".gitignore": "*.bak.ts\n/tmp/\nignored/*.tsx\n",
    "a.bak.ts": "",
    "tmp/e.ts": "",
    "ignored/skip.tsx": "",
    "ignored/.gitignore": "!yes.tsx\n",
    "ignored/yes.tsx": "",
    "out/copy.js": "",
    "node_modules/a.ts": "",
    "vendor/dep.ts": "",
    "other/package.json": "{}",
    "other/unrelated.ts": "",
    "lib/package.json": '{"name":"lib","version":"1.0.0"}',
    "lib/tsconfig.json": '{"files":["main.ts"]}',
    "lib/main.ts": "export const a = 0;",
    "lib/unused.mts": "",
    "lib/ignored.js": "",
    "README.md": "",
  });
  fs.symlinkSync("src/main.ts", path.join(root, "alias.ts"));
  fs.symlinkSync(".", path.join(root, "loop"));
  assert.deepEqual(base(index(t, root)), {
    status: "ok",
    skipped: ["a.ts", "ignored/yes.tsx", "lib/unused.mts", "unused.d.ts", "z.cjs"].map((file) => ({
      file,
      code: "unobserved-source",
    })),
  });
});

test("a selected linked input accounts for its physical file and its declaration output stays out", (t) => {
  const root = project(t, {
    "tsconfig.json": JSON.stringify({
      compilerOptions: { declaration: true, declarationDir: "types" },
      files: ["chosen.ts"],
    }),
    "physical.ts": "export const answer=42;",
    "types/chosen.d.ts": "export declare const answer=42;",
    "unused.ts": "",
  });
  fs.symlinkSync("physical.ts", path.join(root, "chosen.ts"));
  assert.deepEqual(base(index(t, root)), {
    status: "ok",
    skipped: [{ file: "unused.ts", code: "unobserved-source" }],
  });
});

for (const outDir of [".", ".."]) {
  test(`output at ${outDir} does not hide a referenced package's own sources`, (t) => {
    const root = project(t, {
      "tsconfig.json": '{"files":[],"references":[{"path":"./packages/one"}]}',
      "packages/one/package.json": '{"name":"one","version":"1.0.0"}',
      "packages/one/tsconfig.json": JSON.stringify({
        compilerOptions: { outDir },
        files: ["src/x.ts"],
      }),
      "packages/one/src/x.ts": "export const x = 1;",
      "packages/one/src/lost.ts": "",
    });
    assert.deepEqual(base(index(t, root)), {
      status: "ok",
      skipped: [{ file: "packages/one/src/lost.ts", code: "unobserved-source" }],
    });
  });
}

test("only the referenced package inside an output directory is inventoried", (t) => {
  const root = project(t, {
    "tsconfig.json": JSON.stringify({
      compilerOptions: { outDir: "out" },
      files: ["main.ts"],
      references: [{ path: "./alias" }],
    }),
    "main.ts": "export const x = 1;",
    "out/emitted.d.ts": "",
    "out/library/package.json": '{"name":"library","version":"1.0.0"}',
    "out/library/tsconfig.json": '{"compilerOptions":{"outDir":"out"},"files":["lib.ts"]}',
    "out/library/lib.ts": "export const y = 2;",
    "out/library/lost.ts": "",
    "out/library/out/emitted.d.ts": "",
  });
  fs.symlinkSync("out/library", path.join(root, "alias"));
  assert.deepEqual(base(index(t, root)), {
    status: "ok",
    skipped: [{ file: "out/library/lost.ts", code: "unobserved-source" }],
  });
});

test("a source directory can also be an output directory inside the same package", (t) => {
  const root = project(t, {
    "tsconfig.json": JSON.stringify({ files: ["main.ts"], references: [{ path: "./test" }] }),
    "main.ts": "export const x = 1;",
    "test/tsconfig.json": JSON.stringify({
      compilerOptions: { outDir: ".", allowJs: true },
      files: ["t.ts"],
    }),
    "test/t.ts": "export const y = 2;",
    "test/lost.test.ts": "",
    "test/t.js": "",
    "test/t.d.ts": "",
    "test/nested/t.d.mts": "",
    "test/nested/other.cts": "",
  });
  assert.deepEqual(base(index(t, root)), {
    status: "ok",
    skipped: ["test/lost.test.ts", "test/nested/other.cts"].map((file) => ({
      file,
      code: "unobserved-source",
    })),
  });
});
