// describe, the launcher, and the invocations the adapter refuses.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
import { adapter, LAUNCHER, schemaErrors, scratch, writeTree } from "./support/world.ts";

test("describe prints the manifest, valid against its schema", () => {
  const run = adapter(["describe"]);
  assert.equal(run.status, 0);
  const manifest = JSON.parse(run.stdout) as Record<string, unknown>;
  assert.deepEqual(schemaErrors("adapter-manifest.schema.json", manifest), []);
  assert.deepEqual(manifest, {
    contract: "0.6",
    name: "typescript",
    version: "0.1.0",
    languages: ["typescript", "javascript"],
    position_encoding: "utf-16",
    layers: ["base", "syntax", "build"],
    requires: [{ tool: "node", version: ">=22.23.4" }],
    markers: ["tsconfig.json"],
  });
});

test("the launcher runs through a link from another directory", (t) => {
  const dir = scratch(t);
  const link = path.join(dir, "gosanja-adapter-typescript");
  fs.symlinkSync(LAUNCHER, link);
  const run = spawnSync(link, ["describe"], {
    encoding: "utf8",
    env: { PATH: `${path.dirname(process.execPath)}:/usr/bin:/bin` },
  });
  assert.equal(run.status, 0, run.stderr);
  assert.equal((JSON.parse(run.stdout) as { name: string }).name, "typescript");
});

test("the launcher keeps the caller's Node options away from the adapter", (t) => {
  const dir = scratch(t);
  const sentinel = path.join(dir, "preloaded");
  writeTree(dir, {
    "preload.cjs": `require("fs").writeFileSync(${JSON.stringify(sentinel)}, "ran")`,
  });
  const run = spawnSync(LAUNCHER, ["describe"], {
    encoding: "utf8",
    env: {
      PATH: `${path.dirname(process.execPath)}:/usr/bin:/bin`,
      NODE_OPTIONS: `--require ${path.join(dir, "preload.cjs")}`,
    },
  });
  assert.equal(run.status, 0, run.stderr);
  assert.equal(fs.existsSync(sentinel), false, "the preload ran inside the adapter");
});

test("the launcher refuses a Node older than the floor and names both versions", (t) => {
  const dir = scratch(t);
  writeTree(dir, { node: "#!/bin/sh\necho v22.23.3\n" });
  fs.chmodSync(path.join(dir, "node"), 0o755);
  const run = spawnSync(LAUNCHER, ["describe"], {
    encoding: "utf8",
    env: { PATH: `${dir}:/usr/bin:/bin` },
  });
  assert.equal(run.status, 1);
  assert.match(run.stderr, /needs node 22\.23\.4 or later, and .* is 22\.23\.3/);
  assert.equal(run.stdout, "");
});

test("the launcher says so when there is no node on PATH", (t) => {
  const dir = scratch(t);
  const run = spawnSync("/bin/sh", [LAUNCHER, "describe"], {
    encoding: "utf8",
    env: { PATH: dir },
  });
  assert.equal(run.status, 1);
  assert.match(run.stderr, /needs node 22\.23\.4 or later on PATH/);
});

const refusals: [string, (root: string, out: string) => string[], RegExp][] = [
  [
    "an unknown option",
    (root, out) => ["--root", root, "--out", out, "--jobs", "2"],
    /unknown option "--jobs"/,
  ],
  [
    "an option given twice",
    (root, out) => ["--root", root, "--out", out, "--root", root],
    /--root given twice/,
  ],
  [
    "an option without its value",
    (root, out) => ["--root", root, "--out", out, "--layers"],
    /--layers needs a value/,
  ],
  ["no --out", (root) => ["--root", root], /--root and --out are required/],
  [
    "--layers without base",
    (root, out) => ["--root", root, "--out", out, "--layers", "syntax"],
    /not a layer the adapter offers|must name base/,
  ],
  [
    "a layer named twice",
    (root, out) => ["--root", root, "--out", out, "--layers", "base,base"],
    /base twice/,
  ],
  [
    "the calls layer",
    (root, out) => ["--root", root, "--out", out, "--layers", "base,calls"],
    /"calls", which is not a layer/,
  ],
  [
    "an empty layer name",
    (root, out) => ["--root", root, "--out", out, "--layers", "base,"],
    /"", which is not a layer/,
  ],
];

for (const [name, args, message] of refusals) {
  test(`index refuses ${name} with status 2 and writes nothing`, (t) => {
    const dir = scratch(t);
    const root = path.join(dir, "root");
    const out = path.join(dir, "out");
    writeTree(root, { "tsconfig.json": "{}", "a.ts": "export const a = 1;\n" });
    fs.mkdirSync(out);
    const run = adapter(["index", ...args(root, out)]);
    assert.equal(run.status, 2);
    assert.match(run.stderr, message);
    assert.deepEqual(fs.readdirSync(out), []);
  });
}

test("index refuses an output directory that is not empty", (t) => {
  const dir = scratch(t);
  writeTree(dir, { "root/tsconfig.json": "{}", "out/left": "" });
  const run = adapter(["index", "--root", path.join(dir, "root"), "--out", path.join(dir, "out")]);
  assert.equal(run.status, 2);
  assert.match(run.stderr, /is not an empty directory/);
  assert.deepEqual(fs.readdirSync(path.join(dir, "out")), ["left"]);
});

test("index refuses an output directory inside the root, also through a link", (t) => {
  const dir = scratch(t);
  writeTree(dir, { "root/tsconfig.json": "{}" });
  fs.mkdirSync(path.join(dir, "root", "out"));
  fs.symlinkSync(path.join(dir, "root", "out"), path.join(dir, "link"));
  for (const out of [
    path.join(dir, "root", "out"),
    path.join(dir, "link"),
    path.join(dir, "root"),
  ]) {
    const run = adapter(["index", "--root", path.join(dir, "root"), "--out", out]);
    assert.equal(run.status, 2, out);
    assert.match(run.stderr, /lies in the root|is not an empty directory/);
  }
  assert.deepEqual(fs.readdirSync(path.join(dir, "root", "out")), []);
});

test("index refuses a root that is not a directory", (t) => {
  const dir = scratch(t);
  writeTree(dir, { file: "" });
  fs.mkdirSync(path.join(dir, "out"));
  const run = adapter(["index", "--root", path.join(dir, "file"), "--out", path.join(dir, "out")]);
  assert.equal(run.status, 2);
  assert.match(run.stderr, /is not a directory/);
});

test("an unknown command and no command exit 2 with the usage", () => {
  for (const args of [[], ["serve"], ["describe", "--verbose"]]) {
    const run = adapter(args);
    assert.equal(run.status, 2, args.join(" "));
    assert.match(run.stderr, /^usage: gosanja-adapter-typescript/m);
    assert.equal(run.stdout, "");
  }
});
