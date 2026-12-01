// The adapter as the engine finds and runs it: installed by a link, chosen by its marker.

import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
import {
  copyFixture,
  FIXTURES,
  installed,
  readJson,
  readJsonl,
  runEngine,
  scratch,
  treeHash,
} from "./support/world.ts";

test("the engine lists the installed adapter with its marker and finds node", (t) => {
  const run = runEngine(t, ["adapter", "list"], installed(t));
  assert.equal(run.status, 0, run.stderr);
  assert.match(
    run.stdout,
    /^typescript 0\.1\.0 contract=0\.7 languages=typescript,javascript layers=base,syntax,build markers=tsconfig\.json /m,
  );
  assert.match(run.stdout, /requires node >=22\.23\.4: found /);
});

test("the engine chooses the adapter by tsconfig.json and publishes a snapshot that validates", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "ts-basic");
  copyFixture("ts-basic", root);
  const before = treeHash(root);
  const snapshot = path.join(dir, "snapshot");
  const adapters = installed(t);
  const indexed = runEngine(t, ["index", "--root", root, "--out", snapshot], adapters);
  assert.equal(indexed.status, 0, indexed.stderr);
  const validated = runEngine(t, ["validate", snapshot, "--root", root], adapters);
  assert.equal(validated.status, 0, validated.stderr);
  assert.deepEqual(treeHash(root), before);

  const manifest = readJson(path.join(snapshot, "manifest.json")) as {
    scopes: { adapter: { name: string; contract: string }; layers: Record<string, string> }[];
  };
  assert.equal(manifest.scopes[0]!.adapter.name, "typescript");
  assert.deepEqual(manifest.scopes[0]!.layers, {
    base: "present",
    syntax: "present",
    calls: "absent",
    build: "present",
  });
  // The definitions are those of the raw index the fixture holds: the adapter changed no fact
  // of the base. The file row gains its target from the build layer.
  for (const table of ["entities", "externals"]) {
    assert.deepEqual(
      fs.readFileSync(path.join(snapshot, `${table}.jsonl`), "utf8"),
      fs.readFileSync(path.join(FIXTURES, "ts-basic", "expected", `${table}.jsonl`), "utf8"),
      table,
    );
  }
  const [file] = readJsonl(path.join(snapshot, "files.jsonl"));
  const [raw] = readJsonl(path.join(FIXTURES, "ts-basic", "expected", "files.jsonl"));
  assert.deepEqual(file, { ...raw, targets: ["tsconfig:tsconfig.json"] });
  const relation = readJsonl(path.join(snapshot, "relations.jsonl")).find(
    (row) => row.rel === "ref",
  );
  assert.deepEqual(relation?.sites, [["src/index.ts", 5, 9, 5, 14]]);
  // The syntax layer's call node on `greet` closes over that reference.
  const call = readJsonl(path.join(snapshot, "relations.jsonl")).find((row) => row.rel === "call");
  assert.equal(call?.resolution, "declared");
  assert.equal(call?.src, "adapter:typescript/syntax");
});

test("a root without tsconfig.json is refused by the adapter and no snapshot is published", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "root");
  fs.mkdirSync(root);
  fs.writeFileSync(path.join(root, "a.ts"), "export const a = 1;\n");
  const snapshot = path.join(dir, "snapshot");
  const run = runEngine(
    t,
    ["index", "--adapter", "typescript", "--root", root, "--out", snapshot],
    installed(t),
  );
  assert.equal(run.status, 3, run.stderr);
  assert.match(run.stderr, /config-missing/);
  assert.equal(fs.existsSync(snapshot), false);
});
