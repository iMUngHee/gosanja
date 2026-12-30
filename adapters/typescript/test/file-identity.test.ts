// Which file a reference reaches, by where the named file lies and which package.json owns it.

import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test, type TestContext } from "node:test";
import { installed, readJsonl, runEngine, scratch, writeTree } from "./support/world.ts";

const DECOY = "export function helper() { return 2; }\n";
const TARGET = "export function helper() { return 1; }\n";
const caller = (specifier: string) =>
  `import { helper } from "${specifier}";\nexport const value = helper();\n`;

interface Targets {
  refs: string[];
  calls: string[];
  gaps: Record<string, unknown>[];
}

/** Indexes `root` below a tree of `files` and reads what the references and calls to a
 * `helper` reach. */
function helperTargets(
  t: TestContext,
  files: Record<string, string>,
  scopes: string[] = [],
  link?: { target: string; name: string },
): Targets {
  const dir = scratch(t);
  writeTree(dir, files);
  const root = path.join(dir, "root");
  if (link) fs.symlinkSync(link.target, path.join(root, link.name));
  const out = path.join(dir, "snapshot");
  const adapters = installed(t);
  const layers = "base,syntax,build";
  const indexed = runEngine(
    t,
    [
      ...["index", "--root", root, "--out", out, "--layers", layers],
      ...scopes.flatMap((scope) => ["--scope", `typescript=${scope}`]),
    ],
    adapters,
  );
  assert.equal(indexed.status, 0, indexed.stderr);
  const validated = runEngine(t, ["validate", out, "--root", root], adapters);
  assert.equal(validated.status, 0, validated.stderr);
  const relations = readJsonl(path.join(out, "relations.jsonl"));
  const reached = (rel: string) => [
    ...new Set(
      relations
        .filter((row) => row.rel === rel && String(row.to).includes("helper"))
        .map((row) => String(row.to)),
    ),
  ];
  return {
    refs: reached("ref"),
    calls: reached("call"),
    gaps: readJsonl(path.join(out, "gaps.jsonl")),
  };
}

const outside = (files: Record<string, string>) => ({
  "root/tsconfig.json": '{"files":["main.ts","other.ts"]}',
  "root/main.ts": caller("../shared/other"),
  "root/other.ts": DECOY,
  "shared/other.ts": TARGET,
  ...files,
});

test("a reference out of a root without a named package.json does not reach the root's file of that name", (t) => {
  for (const [name, files] of [
    ["no package.json", {}],
    ["a package.json without a name", { "shared/package.json": '{"type":"module"}' }],
    ["a package.json that is not JSON", { "shared/package.json": '{"name":"shared",}' }],
  ] as const) {
    const { refs, calls, gaps } = helperTargets(t, outside(files));
    assert.deepEqual(refs, ["npm:..:`other.ts`/helper()."], name);
    assert.deepEqual(calls, ["npm:..:`other.ts`/helper()."], name);
    assert.deepEqual(gaps, [], name);
  }
});

test("a JavaScript project's reference out of the root does not reach the root's file of that name", (t) => {
  const { refs, calls } = helperTargets(t, {
    "root/jsconfig.json": '{"compilerOptions":{},"files":["main.js","other.js"]}',
    "root/main.js": caller("../shared/other"),
    "root/other.js": DECOY,
    "shared/other.js": TARGET,
  });
  assert.deepEqual(refs, ["npm:..:`other.js`/helper()."]);
  assert.deepEqual(calls, ["npm:..:`other.js`/helper()."]);
});

test("a reference to another scope is joined when that scope's package.json names it", (t) => {
  const files = {
    "root/a/tsconfig.json": '{"files":["main.ts"]}',
    "root/a/main.ts": caller("../b/other"),
    "root/b/tsconfig.json": '{"files":["other.ts"]}',
    "root/b/other.ts": TARGET,
  };
  assert.deepEqual(helperTargets(t, files, ["a", "b"]).refs, [
    "scope:12:typescript@a:npm:..:`other.ts`/helper().",
  ]);
  const named = { ...files, "root/b/package.json": '{"name":"b","version":"1.0.0"}' };
  assert.deepEqual(helperTargets(t, named, ["a", "b"]).refs, [
    "scope:12:typescript@b:npm:b:`other.ts`/helper().",
  ]);
});

test("a reference to the root's own file, and one to a named package outside it, keep their targets", (t) => {
  const inside = helperTargets(t, outside({ "root/main.ts": caller("./other") }));
  assert.deepEqual(inside.refs, ["npm:.:`other.ts`/helper()."]);
  const named = helperTargets(
    t,
    outside({ "shared/package.json": '{"name":"shared","version":"1.0.0"}' }),
  );
  assert.deepEqual(named.refs, ["npm:shared:`other.ts`/helper()."]);
});

test("a file inside the root is named by its path from the root in every project", (t) => {
  for (const [name, manifest, owner] of [
    ["no package.json", {}, "."],
    ["a named root", { "root/package.json": '{"name":"app","version":"1.0.0"}' }, "app"],
  ] as const) {
    const { refs, calls, gaps } = helperTargets(t, {
      "root/tsconfig.json": '{"files":["other.ts","lib/other.ts"],"references":[{"path":"./app"}]}',
      "root/other.ts": DECOY,
      "root/lib/other.ts": TARGET,
      "root/app/tsconfig.json": '{"compilerOptions":{"composite":true},"include":[".","../lib"]}',
      "root/app/main.ts": caller("../lib/other"),
      "root/app/other.ts": DECOY,
      ...manifest,
    });
    assert.deepEqual(refs, [`npm:${owner}:lib/\`other.ts\`/helper().`], name);
    assert.deepEqual(calls, [`npm:${owner}:lib/\`other.ts\`/helper().`], name);
    assert.deepEqual(gaps, [], name);
  }
});

test("a malformed package.json inside the root leaves its files their path from the root", (t) => {
  const { refs, gaps } = helperTargets(t, {
    "root/tsconfig.json": '{"files":["main.ts","other.ts","lib/other.ts"]}',
    "root/main.ts": caller("./lib/other"),
    "root/other.ts": DECOY,
    "root/lib/package.json": '{"name":"lib",}',
    "root/lib/other.ts": TARGET,
  });
  assert.deepEqual(refs, ["npm:.:lib/`other.ts`/helper()."]);
  assert.deepEqual(gaps, []);
});

for (const [indexed, imported] of [
  ["linked", "lib"],
  ["lib", "linked"],
] as const) {
  test(`an import via ${imported} reaches the same unnamed project indexed via ${indexed}`, (t) => {
    const { refs, calls, gaps } = helperTargets(
      t,
      {
        "root/tsconfig.json": JSON.stringify({
          files: ["main.ts", "other.ts"],
          references: [{ path: "./" + indexed }],
        }),
        "root/main.ts": caller("./" + imported + "/other"),
        "root/other.ts": DECOY,
        "root/lib/tsconfig.json": '{"compilerOptions":{"composite":true},"files":["other.ts"]}',
        "root/lib/other.ts": TARGET,
      },
      [],
      { target: "lib", name: "linked" },
    );
    const expected = ["npm:.:" + indexed + "/`other.ts`/helper()."];
    assert.deepEqual(refs, expected);
    assert.deepEqual(calls, expected);
    assert.deepEqual(gaps, []);
  });
}

test("an exact import keeps its configured document when another project indexes a link first", (t) => {
  for (const order of [
    ["b", "a", "c"],
    ["c", "b", "a"],
  ]) {
    const { refs, calls, gaps } = helperTargets(
      t,
      {
        "root/tsconfig.json": JSON.stringify({
          files: [],
          references: order.map((name) => ({ path: "./" + name })),
        }),
        "root/b/tsconfig.json":
          '{"compilerOptions":{"composite":true},"files":["vendor/other.ts"]}',
        "root/c/tsconfig.json": '{"compilerOptions":{"composite":true},"files":["other.ts"]}',
        "root/c/other.ts": TARGET,
        "root/a/tsconfig.json":
          '{"compilerOptions":{"composite":true},"files":["main.ts"],"references":[{"path":"../b"}]}',
        "root/a/main.ts": caller("../c/other"),
      },
      [],
      { target: "../c", name: "b/vendor" },
    );
    assert.deepEqual(refs, ["npm:.:c/`other.ts`/helper()."]);
    assert.deepEqual(calls, refs);
    assert.deepEqual(gaps, []);
  }
});
