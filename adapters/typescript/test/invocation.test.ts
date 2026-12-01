// describe, the launcher, and the invocations the adapter refuses.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
import pin from "../indexer/pin.json" with { type: "json" };
import {
  adapter,
  copyFixture,
  LAUNCHER,
  PACKAGE,
  schemaErrors,
  scratch,
  writeTree,
} from "./support/world.ts";

test("describe prints the manifest, valid against its schema", () => {
  const run = adapter(["describe"]);
  assert.equal(run.status, 0);
  const manifest = JSON.parse(run.stdout) as Record<string, unknown>;
  assert.deepEqual(schemaErrors("adapter-manifest.schema.json", manifest), []);
  assert.deepEqual(manifest, {
    contract: "0.7",
    name: "typescript",
    version: "0.1.0",
    languages: ["typescript", "javascript"],
    position_encoding: "utf-16",
    layers: ["base", "syntax", "build"],
    requires: [{ tool: "node", version: ">=22.23.4" }],
    markers: ["tsconfig.json", "jsconfig.json", "pnpm-workspace.yaml"],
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

test("what the indexer and the adapter print is passed on through the launcher", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "root");
  writeTree(root, {
    "package.json": '{"name":"probe","version":"1.0.0"}',
    "tsconfig.json": '{"files":["a.ts"],"references":[{"path":"./gone"}]}',
    "a.ts": "export const a = 1;\n",
  });
  fs.mkdirSync(path.join(dir, "out"));
  const run = spawnSync(LAUNCHER, ["index", "--root", root, "--out", path.join(dir, "out")], {
    encoding: "utf8",
    env: { PATH: `${path.dirname(process.execPath)}:/usr/bin:/bin` },
  });
  assert.equal(run.status, 0, run.stderr);
  // scip-typescript names each project it indexes on its standard output, and a missing
  // referenced config on its standard error.
  assert.match(run.stdout, new RegExp(`^\\+ ${root.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")} `, "m"));
  assert.match(run.stderr, /gone \(missing tsconfig\.json\)/);
  const refused = spawnSync(LAUNCHER, ["index"], {
    encoding: "utf8",
    env: { PATH: `${path.dirname(process.execPath)}:/usr/bin:/bin` },
  });
  assert.equal(refused.status, 2);
  assert.match(refused.stderr, /^--root and --out are required\nusage: gosanja-adapter-typescript/);
});

test("the launcher refuses a mismatched compiler or an unpatched indexer", (t) => {
  const dir = scratch(t);
  const pkg = path.join(dir, "pkg");
  fs.mkdirSync(path.join(pkg, "bin"), { recursive: true });
  fs.copyFileSync(LAUNCHER, path.join(pkg, "bin", "gosanja-adapter-typescript"));
  fs.chmodSync(path.join(pkg, "bin", "gosanja-adapter-typescript"), 0o755);
  fs.cpSync(path.join(PACKAGE, "src"), path.join(pkg, "src"), { recursive: true });
  fs.copyFileSync(path.join(PACKAGE, "package.json"), path.join(pkg, "package.json"));
  fs.mkdirSync(path.join(pkg, "indexer"));
  fs.copyFileSync(path.join(PACKAGE, "indexer", "pin.json"), path.join(pkg, "indexer", "pin.json"));
  const modules = path.join(PACKAGE, "node_modules");
  fs.mkdirSync(path.join(pkg, "node_modules"));
  for (const entry of fs.readdirSync(modules)) {
    if (entry === "@sourcegraph" || entry.startsWith(".")) continue;
    fs.symlinkSync(path.join(modules, entry), path.join(pkg, "node_modules", entry));
  }
  // The indexer's own package, with a TypeScript of its own beside it.
  const indexer = path.join(pkg, "node_modules", "@sourcegraph", "scip-typescript");
  const real = path.join(modules, "@sourcegraph", "scip-typescript");
  fs.mkdirSync(indexer, { recursive: true });
  fs.copyFileSync(path.join(real, "package.json"), path.join(indexer, "package.json"));
  fs.cpSync(path.join(real, "dist"), path.join(indexer, "dist"), { recursive: true });
  writeTree(indexer, {
    "node_modules/typescript/package.json": '{"name":"typescript","version":"5.0.0"}',
  });
  const run = spawnSync(path.join(pkg, "bin", "gosanja-adapter-typescript"), ["describe"], {
    encoding: "utf8",
    env: { PATH: `${path.dirname(process.execPath)}:/usr/bin:/bin` },
  });
  assert.equal(run.status, 1, run.stderr);
  assert.equal(run.stdout, "");
  assert.match(
    run.stderr,
    /^gosanja-adapter-typescript: the installation is broken: scip-typescript loads \S*scip-typescript\/node_modules\/typescript\/package\.json, the adapter \S*typescript\/package\.json; run npm ci in /,
  );
  assert.ok(run.stderr.trimEnd().endsWith(` ${pkg}`), run.stderr);

  fs.rmSync(path.join(indexer, "node_modules"), { recursive: true });
  const manifest = path.join(indexer, "dist", "package.json");
  const patched = fs.readFileSync(manifest, "utf8");
  assert.ok(patched.includes(pin.version));
  fs.writeFileSync(manifest, patched.replace(pin.version, pin.upstream));
  const unpatched = spawnSync(path.join(pkg, "bin", "gosanja-adapter-typescript"), ["describe"], {
    encoding: "utf8",
    env: { PATH: `${path.dirname(process.execPath)}:/usr/bin:/bin` },
  });
  assert.equal(unpatched.status, 1, unpatched.stderr);
  assert.equal(unpatched.stdout, "");
  assert.match(unpatched.stderr, /unexpected dist\/package\.json; run node indexer\/pin\.ts apply/);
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
  ["no --root", (_root, out) => ["--out", out], /--root and --out are required/],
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
  // A name that begins with two dots is a directory of the root, not its parent.
  fs.mkdirSync(path.join(dir, "root", "..out"));
  fs.symlinkSync(path.join(dir, "root", "out"), path.join(dir, "link"));
  for (const out of [
    path.join(dir, "root", "out"),
    path.join(dir, "root", "..out"),
    path.join(dir, "link"),
    path.join(dir, "root"),
  ]) {
    const run = adapter(["index", "--root", path.join(dir, "root"), "--out", out]);
    assert.equal(run.status, 2, out);
    assert.match(run.stderr, /lies in the root|is not an empty directory/);
  }
  assert.deepEqual(fs.readdirSync(path.join(dir, "root", "out")), []);
  assert.deepEqual(fs.readdirSync(path.join(dir, "root", "..out")), []);
});

test("index refuses a root or an output that is not a directory, or not there, and names the option", (t) => {
  const dir = scratch(t);
  writeTree(dir, { file: "", "root/tsconfig.json": "{}" });
  fs.mkdirSync(path.join(dir, "out"));
  const file = path.join(dir, "file");
  const gone = path.join(dir, "gone");
  for (const [root, out, message] of [
    [file, path.join(dir, "out"), `--root ${file} is not a directory`],
    [path.join(dir, "root"), file, `--out ${file} is not a directory`],
    [gone, path.join(dir, "out"), `--root ${gone}: ENOENT`],
  ]) {
    const run = adapter(["index", "--root", root!, "--out", out!]);
    assert.equal(run.status, 2, message);
    assert.ok(run.stderr.startsWith(message!), run.stderr);
  }
});

test("index refuses an empty root as its own output", (t) => {
  const dir = scratch(t);
  const run = adapter(["index", "--root", dir, "--out", dir]);
  assert.equal(run.status, 2);
  assert.match(run.stderr, /lies in the root/);
  assert.deepEqual(fs.readdirSync(dir), []);
});

test("an error the adapter does not expect exits 1 with its message", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "ts-basic");
  copyFixture("ts-basic", root);
  const out = path.join(dir, "out");
  fs.mkdirSync(out);
  // An indexer that takes the output directory's write permission away.
  const indexer = path.join(dir, "indexer.mjs");
  writeTree(dir, {
    "indexer.mjs": `import * as fs from "node:fs";\nfs.chmodSync(${JSON.stringify(out)}, 0o555);\n`,
  });
  try {
    const run = adapter(["index", "--root", root, "--out", out], indexer);
    assert.equal(run.status, 1, run.stderr);
    assert.match(run.stderr, /^gosanja-adapter-typescript: Error: EACCES/m);
    assert.doesNotMatch(run.stderr, /^usage:/m);
  } finally {
    fs.chmodSync(out, 0o755);
  }
});

test("an unknown command and no command exit 2 with the usage", () => {
  for (const args of [[], ["serve"], ["describe", "--verbose"]]) {
    const run = adapter(args);
    assert.equal(run.status, 2, args.join(" "));
    assert.match(run.stderr, /^usage: gosanja-adapter-typescript/);
    assert.equal(run.stdout, "");
  }
});
