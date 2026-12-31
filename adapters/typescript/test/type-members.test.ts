import assert from "node:assert/strict";
import * as path from "node:path";
import { test } from "node:test";
import { installed, readJsonl, runEngine, scratch, writeTree } from "./support/world.ts";

test("a type literal keeps its members through a union, array, optional field and parameter", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "project");
  writeTree(root, {
    "package.json": '{"name":"example","version":"1.0.0"}',
    "tsconfig.json":
      '{"compilerOptions":{"strict":true,"target":"es2022","types":[]},"include":["*.ts"]}',
    "lib.ts": `export type Event =
  | { kind: "start"; at: number }
  | { kind: "stop"; code: number };
export type Tasks = readonly { run(): void }[];
export type Item = { data?: { id: number } } | undefined;
export function use(e: Event, jobs: Tasks, item: Item, option: { count: number } | null) {
  if (e.kind === "start") return e.at;
  jobs[0].run();
  return e.code + (item?.data?.id ?? option?.count ?? 0);
}
export function run(input: unknown) {
  const local = input as { address: { city: string } }[];
  return local[0].address.city;
}
export const label = Symbol();
export type Result = { 200: string; [label]: string };
export function status(r: Result) { return r[200] + r[label]; }
`,
  });
  const snapshot = path.join(dir, "snapshot");
  const adapters = installed(t);
  const indexed = runEngine(t, ["index", "--root", root, "--out", snapshot], adapters);
  assert.equal(indexed.status, 0, indexed.stderr);
  const validated = runEngine(t, ["validate", snapshot, "--root", root], adapters);
  assert.equal(validated.status, 0, validated.stderr);
  const entities = readJsonl(path.join(snapshot, "entities.jsonl"));
  const rows = readJsonl(path.join(snapshot, "relations.jsonl"));
  for (const [name, line, read] of [
    ["kind", 2, 7],
    ["kind", 3, 7],
    ["at", 2, 7],
    ["code", 3, 9],
    ["run", 4, 8],
    ["data", 5, 9],
    ["id", 5, 9],
    ["count", 6, 9],
    ["address", 12, 13],
    ["city", 12, 13],
    ["200", 16, 17],
    ["[label]", 16, 17],
  ] as const) {
    const member = entities.find(
      (e) => e.name === name && (e.def as { name: number[] }).name[0] === line - 1,
    );
    assert.ok(member, name + " at " + line);
    const uses = rows
      .filter((r) => r.rel === "ref" && r.to === member.key)
      .flatMap((r) => (r.sites as [string, number][]).map(([, at]) => at + 1));
    assert.deepEqual(uses, [read], name + " at " + line);
  }
});
