import assert from "node:assert/strict";
import * as path from "node:path";
import { test, type TestContext } from "node:test";
import { installed, readJsonl, runEngine, scratch, writeTree } from "./support/world.ts";

function index(t: TestContext, files: Record<string, string>) {
  const dir = scratch(t);
  const root = path.join(dir, "project");
  writeTree(root, { "package.json": '{"name":"example","version":"1.0.0"}', ...files });
  const snapshot = path.join(dir, "snapshot");
  const adapters = installed(t);
  const indexed = runEngine(t, ["index", "--root", root, "--out", snapshot], adapters);
  assert.equal(indexed.status, 0, indexed.stderr);
  const validated = runEngine(t, ["validate", snapshot, "--root", root], adapters);
  assert.equal(validated.status, 0, validated.stderr);
  const entities = readJsonl(path.join(snapshot, "entities.jsonl"));
  const rows = readJsonl(path.join(snapshot, "relations.jsonl"));
  const external = readJsonl(path.join(snapshot, "externals.jsonl"));
  return { entities, rows, external };
}

test("separate projects agree on the declarations of literal members", (t) => {
  const config = (directory: string) =>
    JSON.stringify({ compilerOptions: { target: "es2022", types: [] }, include: [directory] });
  const { entities, rows } = index(t, {
    "tsconfig.json":
      '{"files":[],"references":[{"path":"./tsconfig.lib.json"},{"path":"./tsconfig.spec.json"}]}',
    "tsconfig.lib.json": config("src"),
    "tsconfig.spec.json": config("spec"),
    "src/lib.ts": `export type First = { token: number };
export type Config = { token: number };
export const first = { limit: 1 };
export const config = { limit: 2 };
`,
    "spec/check.ts": `import { config, type Config } from "../src/lib";
export function read(c: Config) {
  return c.token + config.limit;
}
`,
  });
  // Only the second member of each name is used, and the reader never visits the first.
  for (const [name, line, column] of [
    ["token", 1, 11],
    ["limit", 3, 26],
  ] as const) {
    const member = entities.find(
      (e) => e.name === name && (e.def as { name: number[] }).name[0] === line,
    );
    assert.ok(member);
    const targets = rows.filter(
      (r) =>
        r.rel === "ref" &&
        (r.sites as [string, number, number][]).some(
          ([file, row, col]) => file === "spec/check.ts" && row === 2 && col === column,
        ),
    );
    assert.deepEqual(
      targets.map((r) => r.to),
      [member.key],
    );
  }
});

test("contextual and computed string keys resolve to the declared members", (t) => {
  const { entities, rows, external } = index(t, {
    "tsconfig.json": '{"compilerOptions":{"target":"es2022","types":[]},"include":["*.ts"]}',
    "lib.ts": `export type Options = { limit?: number };
export function read(options?: Options) {
  const opts = { limit: 2, ...options } satisfies Options;
  return opts.limit;
}
export const value = { limit: 1 } satisfies Options;
export const limit = value.limit;
export interface Header { ["max-age"]: number }
export const raw = { ["min-age"]: 1 };
export function get(header: Header) { return header["max-age"] + raw["min-age"]; }
`,
  });
  const keys = entities.filter((e) => String(e.name).includes("-age"));
  assert.equal(keys.length, 2);
  for (const key of keys) {
    assert.deepEqual(
      rows
        .filter((r) => r.rel === "ref" && r.to === key.key)
        .flatMap((r) => (r.sites as [string, number][]).map(([, line]) => line + 1)),
      [10],
    );
  }
  const prop = entities.find((e) => e.kind === "typescript:property" && e.name === "limit");
  assert.ok(prop);
  const refs = rows.filter((row) => row.rel === "ref");
  assert.deepEqual(
    refs
      .filter((r) => r.to === prop.key)
      .flatMap((r) => (r.sites as [string, number][]).map(([, line]) => line + 1))
      .sort(),
    [3, 4, 6, 7],
  );
  assert.deepEqual(
    external.filter((e) => String(e.key).startsWith("npm:example:")),
    [],
  );
});
