import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
import { index, scratch, stubIndexer, writeTree } from "../support/world.ts";
import { base } from "./support.ts";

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

test("a project listing only files the compiler does not load is refused before the indexer", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "root");
  writeTree(root, { "tsconfig.json": '{"files":["a.js"]}', "a.js": "export const a = 1;\n" });
  const ran = path.join(dir, "ran.json");
  const indexed = index(t, root, undefined, stubIndexer(dir, { record: ran }));
  assert.deepEqual(base(indexed), { status: "failed", diagnostics: [{ code: "config-invalid" }] });
  assert.equal(fs.existsSync(ran), false);
});
