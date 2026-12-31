import assert from "node:assert/strict";
import * as path from "node:path";
import { test } from "node:test";
import { installed, readJsonl, runEngine, scratch, writeTree } from "./support/world.ts";

test("super and new follow the selected constructor through classes with none of their own", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "project");
  writeTree(root, {
    "package.json": '{"name":"example","version":"1.0.0"}',
    "tsconfig.json": '{"compilerOptions":{"target":"es2022","types":[]},"include":["src"]}',
    "src/base.ts": `export class Parent<T> { constructor(readonly value: T) {} }
export class Middle extends Parent<string> {}
export class Empty {}
`,
    "src/use.ts": `import * as base from "./base";
export class Child extends base.Middle { constructor(){ super("x"); } }
export class Default extends base.Empty { constructor(){ super(); } }
export class Problem extends Error { constructor(){ super("message"); } }
export function use() { return new base.Middle("y"); }
export function empty() { return new base.Empty(); }
export function explicit() { return new Child(); }
`,
  });
  const out = path.join(dir, "snapshot");
  const adapters = installed(t);
  const indexed = runEngine(t, ["index", "--root", root, "--out", out], adapters);
  assert.equal(indexed.status, 0, indexed.stderr);
  const validated = runEngine(t, ["validate", out, "--root", root], adapters);
  assert.equal(validated.status, 0, validated.stderr);
  const rows = readJsonl(path.join(out, "relations.jsonl"));
  const calls = rows.flatMap(({ rel, to, evidence }) =>
    rel === "call"
      ? (evidence as { line: number }[]).map(({ line }) => [line, String(to).split("/").at(-1)])
      : [],
  );
  assert.deepEqual(calls.sort(), [
    [1, "Parent#`<constructor>`()."],
    [2, "Empty#"],
    [3, "Error."],
    [4, "Parent#`<constructor>`()."],
    [5, "Empty#"],
    [6, "Child#`<constructor>`()."],
  ]);
  assert.ok(
    rows.some(
      ({ rel, from, to }) =>
        rel === "ref" && String(from).endsWith("/use().") && String(to).endsWith("/Middle#"),
    ),
  );
});

test("type-only imports supply no constructor calls and a class argument stays a class", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "project");
  writeTree(root, {
    "package.json": '{"name":"example","version":"1.0.0"}',
    "tsconfig.json": '{"compilerOptions":{"target":"es2022","types":[]},"include":["src"]}',
    "src/base.ts": "export class Base { constructor(){} }\n",
    "src/use.ts": `import type { Base } from "./base";
export class Invalid extends Base { constructor(){ super(); } }
export function create() { return new Base(); }
export class Value { constructor(){} }
export class Box { constructor(readonly item: typeof Value){} }
export function box() { return new Box(Value); }
`,
  });
  const out = path.join(dir, "snapshot");
  const adapters = installed(t);
  const result = runEngine(t, ["index", "--root", root, "--out", out], adapters);
  assert.equal(result.status, 0, result.stderr);
  const rows = readJsonl(path.join(out, "relations.jsonl"));
  assert.deepEqual(
    rows.filter((r) => r.rel === "call").map((r) => String(r.to).split("/").at(-1)),
    ["Box#`<constructor>`()."],
  );
  assert.ok(
    rows.some(
      (r) =>
        r.rel === "ref" && String(r.from).endsWith("/box().") && String(r.to).endsWith("/Value#"),
    ),
  );
  assert.deepEqual(
    readJsonl(path.join(out, "gaps.jsonl"))
      .filter((r) => r.gap === "open-call")
      .map((r) => (r.range as number[])[0]),
    [1, 2],
  );
});

test("constructor access modifiers keep the keyword and calls to a bound class expression reach its value", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "project");
  writeTree(root, {
    "package.json": '{"name":"example","version":"1.0.0"}',
    "tsconfig.json": '{"compilerOptions":{"target":"es2022","types":[]},"include":["src"]}',
    "src/main.ts": `export class A { public constructor(public n:number) {} }
export class B extends A { protected constructor(n:number) { super(n); } }
export class C extends B { private constructor() {super(1)} static make() { return new C() } }
export const Expr = class { constructor(z: number) {} }
export class D extends Expr { constructor() {super(3)} }
export class Sub extends Expr {}
export function use(){return [new A(1),new D(),new Expr(1), new Sub(1)]}
`,
  });
  const out = path.join(dir, "snapshot");
  const adapters = installed(t);
  const result = runEngine(t, ["index", "--root", root, "--out", out], adapters);
  assert.equal(result.status, 0, result.stderr);
  const validate = runEngine(t, ["validate", out, "--root", root], adapters);
  assert.equal(validate.status, 0, validate.stderr);
  const calls = readJsonl(path.join(out, "relations.jsonl")).flatMap(({ rel, to, evidence }) =>
    rel === "call"
      ? (evidence as { line: number; col: number }[]).map(({ line, col }) => [
          line,
          col,
          String(to).split("/").at(-1),
        ])
      : [],
  );
  assert.deepEqual(calls.sort(), [
    [1, 61, "A#`<constructor>`()."],
    [2, 50, "B#`<constructor>`()."],
    [2, 87, "C#`<constructor>`()."],
    [4, 45, "Expr."],
    [6, 34, "A#`<constructor>`()."],
    [6, 43, "D#`<constructor>`()."],
    [6, 51, "Expr."],
    [6, 60, "Expr."],
  ]);
  assert.deepEqual(
    readJsonl(path.join(out, "syntax.jsonl"))
      .filter((r) => String(r.key).includes("<constructor>"))
      .map((r) => r.visibility),
    ["public", "protected", "private", undefined],
  );
});
