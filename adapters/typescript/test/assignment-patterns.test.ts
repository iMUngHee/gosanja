import assert from "node:assert/strict";
import * as path from "node:path";
import { test, type TestContext } from "node:test";
import { installed, readJsonl, runEngine, scratch, writeTree } from "./support/world.ts";

function index(t: TestContext, source: string) {
  const dir = scratch(t);
  const root = path.join(dir, "project");
  writeTree(root, {
    "package.json": '{"name":"example","version":"1.0.0"}',
    "tsconfig.json":
      '{"compilerOptions":{"strict":true,"target":"es2022","types":[]},"include":["src"]}',
    "src/use.ts": source,
  });
  const snapshot = path.join(dir, "snapshot");
  const adapters = installed(t);
  const indexed = runEngine(t, ["index", "--root", root, "--out", snapshot], adapters);
  assert.equal(indexed.status, 0, indexed.stderr);
  const validated = runEngine(t, ["validate", snapshot, "--root", root], adapters);
  assert.equal(validated.status, 0, validated.stderr);
  const entities = readJsonl(path.join(snapshot, "entities.jsonl"));
  const rows = readJsonl(path.join(snapshot, "relations.jsonl"));
  return { entities, rows };
}

function lines(rows: Record<string, unknown>[], symbol: string) {
  return rows
    .filter((r) => r.rel === "ref" && String(r.to).endsWith("/" + symbol))
    .flatMap((r) => (r.sites as [string, number][]).map(([, line]) => line + 1))
    .sort((a, b) => a - b);
}

test("object assignment patterns read the source property and retain the target binding", (t) => {
  const { entities, rows } = index(
    t,
    `export class Box {
  size = 1;
  get value() { return 1; }
  set value(n: number) {}
  run() {}
}
export let size: number, n: number, run: () => void;
export function load(box: Box, wrap: {child: Box}) {
  ({size} = box);
  ({size: n} = box);
  ({value: n} = box);
  for ({value: n} of [box]) {}
  ({child: {size: n}} = wrap);
  ([{run}] = [box]);
  ({"size": n} = box);
  ({["size"]: n} = box);
  ({size = 1} = box);
  ({value: box.value} = box);
  const copy = {size, value: n};
  return copy;
}
`,
  );
  const properties = entities
    .filter((r) => r.kind === "typescript:property" && r.name === "size")
    .map((r) => (r.def as { name: number[] }).name[0]!);
  // The class and the ordinary object literal define size. Assignment patterns do not.
  assert.deepEqual(
    properties.sort((a, b) => a - b),
    [1, 18],
  );
  assert.deepEqual(lines(rows, "Box#size."), [9, 10, 13, 15, 16, 17]);
  assert.deepEqual(lines(rows, "Box#`<get>value`()."), [11, 12, 18]);
  assert.deepEqual(lines(rows, "Box#`<set>value`()."), [18]);
  assert.deepEqual(lines(rows, "Box#run()."), [14]);
  assert.deepEqual(lines(rows, "size."), [9, 17, 19]);
  assert.deepEqual(lines(rows, "n."), [10, 11, 12, 13, 15, 16, 19]);
  assert.deepEqual(lines(rows, "run."), [14]);
});

test("nested patterns keep the source beside a default and follow array rest elements", (t) => {
  const { rows } = index(
    t,
    `export class Box { size = 1; }
export class Tin { size = 2; }
export let n: number;
export function load(w: { maybe?: Box; list: Box[]; pair: [Tin, Box] }) {
  ({ maybe: {size: n} = new Tin() } = w);
  ({ list: [{size: n}] = [] } = w);
  [{size: n} = new Tin()] = w.list;
  [...[{size: n}]] = w.list;
  [, ...[{size: n}]] = w.pair;
  [, ...{length: n}] = w.list;
}
`,
  );
  assert.deepEqual(lines(rows, "Box#size."), [5, 6, 7, 8, 9]);
  assert.deepEqual(lines(rows, "Tin#size."), [5, 7]);
  assert.deepEqual(lines(rows, "Array#length."), [10]);
  assert.deepEqual(lines(rows, "n."), [5, 6, 7, 8, 9, 10]);
});

test("tuple rest, computed keys and literal sources keep the original declaration", (t) => {
  const { entities, rows } = index(
    t,
    `export class Box { size = 1; }
export class Tin { size = 2; }
export let n: number;
export const key = "box";
export function load(w: {box: Box}, row: [Tin, ...Box[]], cells: [string, ...Box[]], tail: [...Tin[], Box]) {
  [, {size: n} = new Box()] = row;
  [, ...[{size: n}]] = row;
  [, {size: n}] = cells;
  ({ [key]: {size: n} } = w);
  ({ [key]: {size: n} = new Tin() } = w);
  ({size: n} = {size: 4});
  const {"size": a} = w.box;
  const {["size"]: b} = w.box;
  const name = "size";
  ({[name]: n} = w.box);
  [{size: n} = {}] = tail;
}
`,
  );
  assert.deepEqual(lines(rows, "Box#size."), [6, 7, 8, 9, 10, 12, 13, 15, 16]);
  assert.deepEqual(lines(rows, "Tin#size."), [10, 16]);
  assert.deepEqual(lines(rows, "key."), [9, 10]);
  const literal = entities.find(
    (e) => e.name === "size" && (e.def as { name: number[] }).name[0] === 10,
  );
  assert.ok(literal);
  assert.deepEqual(
    rows.filter((r) => r.rel === "ref" && r.to === literal.key).flatMap((r) => r.sites),
    [["src/use.ts", 10, 4, 10, 8]],
  );
  assert.deepEqual(
    entities
      .filter((e) => e.name === "size")
      .map((e) => (e.def as { name: number[] }).name[0]! + 1)
      .sort((a, b) => a - b),
    [1, 2, 11],
  );
});
