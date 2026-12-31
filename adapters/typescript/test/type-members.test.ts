import assert from "node:assert/strict";
import * as path from "node:path";
import { test, type TestContext } from "node:test";
import { installed, readJsonl, runEngine, scratch, writeTree } from "./support/world.ts";

/** Index one file. `readers` gives the lines that refer to a member, by its name and line. */
function readersOf(t: TestContext, file: string, source: string) {
  const dir = scratch(t);
  const root = path.join(dir, "project");
  writeTree(root, {
    "package.json": '{"name":"example","version":"1.0.0"}',
    "tsconfig.json": `{"compilerOptions":{"strict":true,"target":"es2022","types":[],"jsx":"preserve"},"files":["${file}"]}`,
    [file]: source,
  });
  const snapshot = path.join(dir, "snapshot");
  const adapters = installed(t);
  const indexed = runEngine(t, ["index", "--root", root, "--out", snapshot], adapters);
  assert.equal(indexed.status, 0, indexed.stderr);
  const validated = runEngine(t, ["validate", snapshot, "--root", root], adapters);
  assert.equal(validated.status, 0, validated.stderr);
  const entities = readJsonl(path.join(snapshot, "entities.jsonl"));
  const refs = readJsonl(path.join(snapshot, "relations.jsonl")).filter((r) => r.rel === "ref");
  const readers = (name: string, line: number) => {
    const member = entities.find(
      (e) => e.name === name && (e.def as { name: number[] }).name[0] === line - 1,
    );
    if (member === undefined) return undefined;
    return refs
      .filter((r) => r.to === member.key)
      .flatMap((r) => (r.sites as [string, number][]).map(([, at]) => at + 1))
      .sort((a, b) => a - b);
  };
  return { readers, refs };
}

test("a type literal keeps its members through a union, array, optional field and parameter", (t) => {
  const { readers } = readersOf(
    t,
    "lib.ts",
    `export type Event =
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
  );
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
    assert.deepEqual(readers(name, line), [read], name + " at " + line);
  }
});

test("an object written for a union refers to the members of the types that it can have", (t) => {
  const { readers } = readersOf(
    t,
    "lib.tsx",
    `export type Action =
  | { type: "add"; id: number; tag: string }
  | { type: "remove"; id: number };
export interface Shown { open: true; title: string }
export interface Hidden { open: false; reason: string }
export type State = Shown | Hidden;
declare const tag: string, open: boolean, send: (action: Action) => void;
send({ type: "add", id: 1, tag });
send({ type: "remove", id: 2 });
export const state: State | undefined = { open: false, reason: "busy" };
export const unknown = { open, title: "x", reason: "y" } as State;
declare namespace JSX { interface Element {} interface ElementAttributesProperty { props: {} } }
declare function View(props: State): JSX.Element;
export const view = <View open={true} title="x" />;
`,
  );
  for (const [name, line, reads] of [
    ["type", 2, [8]],
    ["id", 2, [8]],
    ["tag", 2, [8]],
    ["type", 3, [9]],
    ["id", 3, [9]],
    ["open", 4, [11, 14]],
    ["title", 4, [11, 14]],
    ["open", 5, [10, 11]],
    ["reason", 5, [10, 11]],
  ] as const) {
    assert.deepEqual(readers(name, line), reads, name + " at " + line);
  }
  assert.equal(readers("tag", 8), undefined);
  assert.equal(readers("reason", 10), undefined);
});

test("a read of a checked literal reaches the members that the literal was written for", (t) => {
  const { readers, refs } = readersOf(
    t,
    "lib.ts",
    `interface A { a: number; size: number; run(): void }
interface B { b: number; size: number; run(): void }
interface C { c: number }
interface Box<T> { value: T }
interface Meter { get level(): number; set level(n: number) }
const made = { a: 1, size: 2, run() {} } satisfies A | B | C;
made.a + made.size;
const { size } = made;
made.run();
const box = { value: Math.random() } satisfies Box<string> | Box<number>;
box.value;
const meter = { level: 1 } satisfies Meter | C;
meter.level;
const copy = { a: 3, size: 4, run() {} } satisfies typeof made;
copy.size;
declare function keep<T>(value: T | { a: number }): T;
keep({ a: 1, extra: 2 });
function early() { return late.size; }
let n: number;
const late = ({ size: n } =
  { size: 5 });
const first = ({ p: { q: n } = { q: 7 } } =
  { p: { q: 8 } });
first.p.q;
const second = ([{ q: n } = { q: 9 }] =
  [{ q: 10 }]);
second[0].q;
const { r: { z } = { z: 11 } } =
  { r: { z: 12 } };
function open({ w } = { w: { v: 13 } }) { return w.v; }
open({ w: { v: 14 } });
function param({ w = { j: 15 } } =
  { w: { j: 16 } }) { return w.j; }
function bound({ a: { b: { y } = { y: 17 } } =
  { b: { y: 18 } } }) { return y; }
let typed: C;
({ p: typed = { c: 19 } } =
  { p: { c: 20 } });
declare function mixin<T extends new () => object>(base: T): T;
const Mixed = mixin(class { bind() {} });
new Mixed().bind();
`,
  );
  for (const [name, line, reads] of [
    ["a", 1, [6, 7, 14]],
    ["size", 1, [6, 7, 8, 14, 15]],
    ["run", 1, [6, 9, 14]],
    ["size", 2, [6, 7, 8, 14, 15]],
    ["value", 4, [10, 11]],
    ["<get>level", 5, [12, 13]],
    ["<set>level", 5, [12]],
    ["extra", 17, []],
    ["size", 21, [18, 20]],
    ["q", 22, [22]],
    ["q", 23, [22, 24]],
    ["q", 25, [25]],
    ["q", 26, [25, 27]],
    ["z", 29, [28, 28]],
    ["v", 30, [30, 31]],
    ["j", 33, [32, 33]],
    ["y", 34, []],
    ["y", 35, [34]],
    ["c", 3, [37, 38]],
  ] as const) {
    assert.deepEqual(readers(name, line), reads, name + " at " + line);
  }
  // The class is written where a constructor is expected, but its method is no literal's property.
  assert.deepEqual(
    refs.filter((r) => String(r.to).includes("bind")),
    [],
  );
});
