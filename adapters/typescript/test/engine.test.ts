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
  writeTree,
} from "./support/world.ts";

test("the engine lists the installed adapter with its marker and finds node", (t) => {
  const run = runEngine(t, ["adapter", "list"], installed(t));
  assert.equal(run.status, 0, run.stderr);
  assert.match(
    run.stdout,
    /^typescript 0\.6\.0 contract=0\.9 languages=typescript,javascript layers=base,syntax,build markers=tsconfig\.json,jsconfig\.json,pnpm-workspace\.yaml /m,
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

test("a base-only snapshot locates regular and empty unresolved modules in UTF-8 source bytes", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "project");
  writeTree(root, {
    "package.json": '{"name":"probe","version":"1.0.0","type":"module"}',
    "tsconfig.json": '{"include":["src"]}',
    "src/index.ts":
      'import /* 🦀 */ "unavailable";\nimport /* 🦀 */ "";\nexport const available = 1;\n',
  });
  const out = path.join(dir, "out");
  const adapters = installed(t);
  const indexed = runEngine(
    t,
    ["index", "--root", root, "--out", out, "--layers", "base"],
    adapters,
  );
  assert.equal(indexed.status, 0, indexed.stderr);
  const validated = runEngine(t, ["validate", out, "--root", root], adapters);
  assert.equal(validated.status, 0, validated.stderr);
  assert.deepEqual(readJsonl(path.join(out, "gaps.jsonl")), [
    {
      gap: "unresolved-module",
      file: "src/index.ts",
      range: [0, 18, 0, 31],
      layer: "base",
      src: "adapter:typescript/base",
    },
    {
      gap: "unresolved-module",
      file: "src/index.ts",
      range: [1, 18, 1, 20],
      layer: "base",
      src: "adapter:typescript/base",
    },
  ]);
});

test("a change is followed through a Svelte component to the Astro page that renders it", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "project");
  writeTree(root, {
    "package.json": '{"name":"probe","version":"1.0.0","type":"module"}',
    "tsconfig.json": '{"include":["src"]}',
    "src/lib.ts": "export function format(n: number) { return `${n}`; }\n",
    "src/Badge.svelte":
      '<script lang="ts">\n  import { format } from "./lib";\n  let { n }: { n: number } = $props();\n</script>\n<b>🦀 {format(n)}</b>\n',
    "src/Page.astro": '---\nimport Badge from "./Badge.svelte";\n---\n<p>🦀 <Badge n={1} /></p>\n',
    "src/Other.astro": "<p>{1}</p>\n",
  });
  const out = path.join(dir, "out");
  const adapters = installed(t);
  const indexed = runEngine(t, ["index", "--root", root, "--out", out], adapters);
  assert.equal(indexed.status, 0, indexed.stderr);
  const validated = runEngine(t, ["validate", out, "--root", root], adapters);
  assert.equal(validated.status, 0, validated.stderr);

  // Columns count UTF-8 bytes here, four of them for the crab.
  const sites = readJsonl(path.join(out, "relations.jsonl"))
    .filter(({ from }) => String(from).includes("Page.astro"))
    .flatMap((relation) => relation.sites as unknown[])
    .map((site) => JSON.stringify(site));
  assert.deepEqual(sites.sort(), [
    '["src/Page.astro",1,18,1,34]',
    '["src/Page.astro",1,7,1,12]',
    '["src/Page.astro",3,15,3,16]',
    '["src/Page.astro",3,9,3,14]',
  ]);
  const impact = runEngine(t, ["impact", out, "format", "--depth", "2"], adapters);
  assert.equal(impact.status, 0, impact.stderr);
  assert.match(
    impact.stdout,
    /\n {2}2 steps {2}code outside definitions in 1 file\n {4}src\/Page\.astro /,
  );
  assert.doesNotMatch(impact.stdout, /Other\.astro/);
});

test("a JSON module a project includes is a file whose names references reach", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "project");
  writeTree(root, {
    "package.json": '{"name":"probe","version":"1.0.0","type":"module"}',
    "tsconfig.json": JSON.stringify({
      compilerOptions: { module: "nodenext", resolveJsonModule: true },
      include: ["src", "src/*.json"],
    }),
    "src/data.json": '{\n  "🦀": 1, "title": "hi",\n  "nested": { "deep key": [1] }\n}\n',
    "src/index.ts":
      'import data from "./data.json" with { type: "json" };\nexport const title = data.title;\n',
  });
  const out = path.join(dir, "out");
  const adapters = installed(t);
  const indexed = runEngine(t, ["index", "--root", root, "--out", out], adapters);
  assert.equal(indexed.status, 0, indexed.stderr);
  const validated = runEngine(t, ["validate", out, "--root", root], adapters);
  assert.equal(validated.status, 0, validated.stderr);

  const files = readJsonl(path.join(out, "files.jsonl"));
  assert.deepEqual(
    files.map(({ path, language, targets }) => [path, language, targets]),
    [
      ["src/data.json", "json", ["tsconfig:tsconfig.json"]],
      ["src/index.ts", "typescript", ["tsconfig:tsconfig.json"]],
    ],
  );
  const entities = readJsonl(path.join(out, "entities.jsonl"));
  const inData = entities.filter(
    (row) => (row.def as { file?: string } | undefined)?.file === "src/data.json",
  );
  // A name is shown as the parser reads it. Its key counts the properties of that name before it.
  assert.deepEqual(inData.map(({ name, key_stability }) => [name, key_stability]).sort(), [
    ["data.json", undefined],
    ["deep key", "positional"],
    ["nested", "positional"],
    ["title", "positional"],
    ["🦀", "positional"],
  ]);
  const title = inData.find(({ name }) => name === "title");
  const module = inData.find(({ key }) => String(key).endsWith("`data.json`/"));
  assert.ok(title && module, JSON.stringify(inData));
  assert.deepEqual((title.def as { name: number[] }).name, [1, 13, 1, 20]);
  const reached = readJsonl(path.join(out, "relations.jsonl"))
    .filter(({ rel, sites }) => rel === "ref" && (sites as [string][])[0]![0] === "src/index.ts")
    .map(({ to }) => to);
  assert.ok(reached.includes(title.key) && reached.includes(module.key), String(reached));
  assert.ok(
    !readJsonl(path.join(out, "externals.jsonl")).some((row) =>
      (row.symbol as string).includes("data.json"),
    ),
  );
  assert.deepEqual(
    readJsonl(path.join(out, "gaps.jsonl")).filter(({ gap }) => gap === "skipped-file"),
    [],
  );
});

for (const [route, references, indexedLib] of [
  ["physical", ["./packages/lib"], "packages/lib"],
  ["physical and alias", ["./packages/lib", "./linked-lib"], "packages/lib"],
  ["one alias", ["./other-link"], "other-link"],
  ["two aliases", ["./other-link", "./linked-lib"], "linked-lib"],
] as const) {
  test(`explicit project references redirect emitted declarations to indexed sources (${route})`, (t) => {
    const dir = scratch(t);
    const root = path.join(dir, "project");
    const config = {
      compilerOptions: { target: "es2022", module: "nodenext", types: [], noEmit: true },
      include: ["src"],
      references: references.map((path) => ({ path })),
    };
    const libPackage = (types: string) =>
      JSON.stringify({
        name: "ref-lib",
        version: "1.0.0",
        type: "module",
        exports: { ".": { types, default: "./dist/index.js" } },
      });
    writeTree(root, {
      "package.json": '{"name":"ref-app","version":"1.0.0","type":"module"}',
      "tsconfig.json": JSON.stringify(config),
      "src/main.ts": 'import { plain } from "ref-lib";\nexport const usePlain = plain();\n',
      "packages/lib/package.json": libPackage("./dist/index.d.ts"),
      "packages/lib/tsconfig.json": JSON.stringify({
        compilerOptions: {
          target: "es2022",
          module: "nodenext",
          types: [],
          composite: true,
          rootDir: "src",
          outDir: "dist",
        },
        include: ["src"],
      }),
      "packages/lib/src/index.ts": "export function plain() { return 1; }\n",
    });
    fs.symlinkSync("packages/lib", path.join(root, "linked-lib"));
    fs.symlinkSync("packages/lib", path.join(root, "other-link"));
    fs.mkdirSync(path.join(root, "node_modules"));
    fs.symlinkSync("../packages/lib", path.join(root, "node_modules/ref-lib"));
    const adapters = installed(t);
    const source = [["npm:ref-lib:src/`index.ts`/plain().", "declared"]];
    const declaration = [["npm:ref-lib:dist/`index.d.ts`/plain().", "declared"]];
    const calls = (name: string, extraFiles: string[] = []) => {
      const out = path.join(dir, name);
      const indexed = runEngine(t, ["index", "--root", root, "--out", out], adapters);
      assert.equal(indexed.status, 0, indexed.stderr);
      const validated = runEngine(t, ["validate", out, "--root", root], adapters);
      assert.equal(validated.status, 0, validated.stderr);
      assert.deepEqual(
        readJsonl(path.join(out, "files.jsonl")).map(({ path }) => path),
        [`${indexedLib}/src/index.ts`, ...extraFiles, "src/main.ts"],
      );
      assert.deepEqual(
        readJsonl(path.join(out, "gaps.jsonl")).filter(({ gap }) => gap === "symbol-collision"),
        [],
      );
      assert.equal(
        readJsonl(path.join(out, "entities.jsonl")).filter(({ name }) => name === "plain").length,
        1,
      );
      return readJsonl(path.join(out, "relations.jsonl"))
        .filter(({ rel }) => rel === "call")
        .map(({ to, resolution }) => [to, resolution]);
    };
    const unbuilt = calls("unbuilt");
    writeTree(root, {
      "packages/lib/dist/index.d.ts": "export declare function plain(): number;\n",
    });
    const built = calls("built");
    if (route === "two aliases") {
      writeTree(root, {
        "tsconfig.json": JSON.stringify({
          ...config,
          include: ["src", "packages/lib/src/index.ts"],
        }),
      });
      assert.deepEqual(calls("shared source"), source);
      writeTree(root, {
        "tsconfig.json": '{"files":[],"references":[{"path":"./src"},{"path":"./linked-lib"}]}',
        "src/tsconfig.json": JSON.stringify({
          ...config,
          include: ["main.ts"],
          references: [{ path: "../bridge" }],
        }),
        "bridge/tsconfig.json":
          '{"files":[],"references":[{"path":"../other-link/tsconfig.json"}]}',
      });
      assert.deepEqual(calls("transitive reference"), source);
      writeTree(root, {
        "tsconfig.json": JSON.stringify({
          ...config,
          references: [{ path: "./packages/lib/tsconfig.tools.json" }, ...config.references],
        }),
        "packages/lib/tsconfig.tools.json":
          '{"compilerOptions":{"composite":true,"outDir":"tools-dist"},"files":["tools.ts"]}',
        "packages/lib/tools.ts": "export const tool = 1;\n",
      });
      assert.deepEqual(calls("two configs in one directory", ["packages/lib/tools.ts"]), source);
    }
    writeTree(root, {
      "tsconfig.json": JSON.stringify({
        ...config,
        compilerOptions: {
          ...config.compilerOptions,
          disableSourceOfProjectReferenceRedirect: true,
        },
      }),
    });
    const declarationOptOut = calls("declaration-opt-out");
    writeTree(root, { "packages/lib/package.json": libPackage("./src/index.ts") });
    const sourceOptOut = calls("source-opt-out");
    assert.deepEqual(
      { unbuilt, built, declarationOptOut, sourceOptOut },
      {
        unbuilt: source,
        built: source,
        declarationOptOut: declaration,
        sourceOptOut: source,
      },
    );
  });
}

test("calls use the function of a function-namespace merge with type declarations", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "project");
  const file = "src/consumer.ts";
  const definitions = "src/definitions.ts";
  writeTree(root, {
    "package.json": '{"name":"probe","version":"1.0.0"}',
    "tsconfig.json": '{"include":["src"]}',
    "src/function.d.ts": "declare function Cross(): number;\n",
    "src/namespace.d.ts": "declare namespace Cross { const marker: number; }\n",
    [definitions]: `export function Point(value: number): number;
export function Point(value: string): string;
export function Point(value: number | string) { return value; }
export namespace Point { export const origin = 0; }
export function Tag(parts: TemplateStringsArray) { return parts[0]; }
export namespace Tag { export const marker = 1; }
export interface Point { pointType: number; }
export type Tag = { marker: number };
`,
    [file]: `import { Point } from "./definitions";
import * as values from "./definitions";
import type * as types from "./definitions";
export const direct = Point(1);
export const qualified = values.Point(2);
export const optional = values.Point?.(3);
export const text = values.Tag\`value\`;
export const member = values.Point.origin;
export const typeOnly = types.Point(4);
export type PointType = typeof values.Point;
export const constructed = new values.Point(5);
export const cross = Cross();
`,
  });
  const out = path.join(dir, "snapshot");
  const adapters = installed(t);
  const indexed = runEngine(t, ["index", "--root", root, "--out", out], adapters);
  assert.equal(indexed.status, 0, indexed.stderr);
  const validated = runEngine(t, ["validate", out, "--root", root], adapters);
  assert.equal(validated.status, 0, validated.stderr);

  const entities = readJsonl(path.join(out, "entities.jsonl"));
  const point = entities.find(({ name, group }) => name === "Point" && group === true);
  const namespace = entities.find(
    ({ name, kind }) => name === "Point" && kind === "typescript:namespace",
  );
  const tag = entities.find(({ name, kind }) => name === "Tag" && kind === "typescript:function");
  const cross = entities.find(
    ({ name, kind }) => name === "Cross" && kind === "typescript:function",
  );
  assert.ok(point && namespace && tag && cross);
  assert.deepEqual(namespace.def, {
    file: definitions,
    name: [3, 17, 3, 22],
    body: [3, 0, 3, 51],
    body_src: "adapter:typescript/syntax",
  });
  assert.equal(entities.find(({ name }) => name === "origin")?.parent, namespace.key);
  const relations = readJsonl(path.join(out, "relations.jsonl"));
  const calls = relations
    .filter(({ rel }) => rel === "call")
    .flatMap(({ to, resolution, evidence }) => {
      assert.equal(resolution, "declared");
      return (evidence as { file: string; line: number }[]).map((site) => {
        assert.equal(site.file, file);
        return { line: site.line, to };
      });
    })
    .sort((a, b) => a.line - b.line);
  assert.deepEqual(calls, [
    { line: 3, to: point.key },
    { line: 4, to: point.key },
    { line: 5, to: point.key },
    { line: 6, to: tag.key },
    { line: 10, to: point.key },
    { line: 11, to: cross.key },
  ]);
  for (const line of [7, 8, 9]) {
    const refs = relations
      .filter(
        ({ rel, sites }) =>
          rel === "ref" &&
          (sites as [string, number][]).some(([site, row]) => site === file && row === line),
      )
      .map(({ to }) => to);
    assert.ok(refs.includes(point.key), `function reference on line ${line}`);
    assert.ok(refs.includes(namespace.key), `namespace reference on line ${line}`);
  }
  const gaps = readJsonl(path.join(out, "gaps.jsonl"));
  assert.deepEqual(
    gaps
      .filter((row) => row.gap === "open-call")
      .map((row) => [row.file, (row.range as number[])[0]]),
    [[file, 8]],
  );
});

test("a call or new of a merged name goes to the one declaration the checker resolves", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "project");
  const calls = {
    // A library value is one variable beside the types of its name.
    "String(1)": "String.",
    "Number(1)": "Number.",
    "Date()": "Date.",
    "new Date()": "Date.",
    'new Error("e")': "Error.",
    "new Map<string, number>()": "Map.",
    "new globalThis.Set([1])": "Set.",
    // Overloads that several library files add to one interface.
    "Object.keys({})": "`lib.es2015.core.d.ts`/ObjectConstructor#keys().",
    'Object.keys("a")': "`lib.es2015.core.d.ts`/ObjectConstructor#keys().",
    "Array.from([1])": "`lib.es2015.iterable.d.ts`/ArrayConstructor#from().",
    "Promise.all([1])": "`lib.es2015.promise.d.ts`/PromiseConstructor#all().",
    "Promise.all(new Set([1]))": "`lib.es2015.iterable.d.ts`/PromiseConstructor#all().",
    // Values of the project.
    "new factory(1)": "`values.ts`/factory.",
    "merged(1)": "`values.ts`/merged.",
    "new Merged(1)": "`values.ts`/Merged#`<constructor>`().",
    "new Bare()": "`values.ts`/Bare#",
    "new Fields().make()": "`values.ts`/Fields#make.",
    // Nothing tells which declaration these call.
    "either.go()": null,
    "space.run(1)": null,
    "both.run(1)": null,
    "self.run(1)": null,
    "twice(1)": null,
    "new One()": null,
    "pick()": null,
    "typed.String(1)": null,
    'mixed.go("s")': null,
    'new mixed.C("s")': null,
    "mixed.tag`s`": null,
  };
  const sites = Object.keys(calls);
  writeTree(root, {
    "package.json": '{"name":"probe","version":"1.0.0"}',
    "tsconfig.json": JSON.stringify({
      compilerOptions: { target: "es2022", allowJs: true, types: [] },
      include: ["src"],
    }),
    "src/one.js": "function twice(n) { return n; }\n",
    "src/two.js": "function twice(n) { return n + 1; }\n",
    "src/values.ts": `export declare const factory: { new (n: number): object };
export interface merged { a: number }
export const merged = function (n: number) { return n; };
export interface Merged { a: number }
export class Merged { constructor(readonly n: number) {} }
export class Fields { make = factory as unknown as () => void; }
export class Bare {}
export interface Left { go(): void }
export interface Right { go(): void }
export interface Named {
  go(n: number): void;
  C: new (n: number) => object;
  tag(s: TemplateStringsArray, n: number): void;
}
export declare namespace One { function run(n: number): void; }
export declare namespace Two { function run(n: number): void; }
export class Self { static run(n: number) {} }
`,
    "src/augment.ts": `import "./values";
declare module "./values" { interface Self { run(n: number): void } }
`,
    "src/use.ts": `import { Bare, Fields, type Left, Merged, type Named, One, type Right, Self, Two, factory, merged } from "./values";
declare const space: typeof One | typeof Two;
declare const both: typeof One & typeof Two;
declare const self: Self | typeof Self;
declare const typed: { String(n: number): void } & { String(n: string): void };
declare const mixed: Named &
  { go(s: string): void; C: new (s: string) => object; tag(s: TemplateStringsArray): void };
export function use(either: Left | Right, all: { pick: () => void }) {
  const { pick } = all;
${sites.map((site) => `  ${site};\n`).join("")}}
`,
  });
  const out = path.join(dir, "snapshot");
  const adapters = installed(t);
  const indexed = runEngine(t, ["index", "--root", root, "--out", out], adapters);
  assert.equal(indexed.status, 0, indexed.stderr);
  const validated = runEngine(t, ["validate", out, "--root", root], adapters);
  assert.equal(validated.status, 0, validated.stderr);

  const first = 9;
  const file = "src/use.ts";
  const found = new Map<number, string[]>();
  for (const { rel, to, evidence } of readJsonl(path.join(out, "relations.jsonl"))) {
    if (rel !== "call") continue;
    for (const site of evidence as { file: string; line: number }[]) {
      if (site.file === file) found.set(site.line, [...(found.get(site.line) ?? []), to as string]);
    }
  }
  const open = readJsonl(path.join(out, "gaps.jsonl"))
    .filter((row) => row.gap === "open-call" && row.file === file)
    .map((row) => (row.range as number[])[0]!);
  for (const [i, [site, expected]] of Object.entries(calls).entries()) {
    const targets = (found.get(first + i) ?? []).filter(
      // The arguments and receivers of two sites hold a \`new\` of their own.
      (to) =>
        !(site.startsWith("Promise.all(new") && to.endsWith("/Set.")) &&
        !(site === "new Fields().make()" && to.endsWith("/Fields#")),
    );
    if (expected === null) {
      assert.deepEqual(targets, [], site);
      assert.ok(open.includes(first + i), `${site} is an open call`);
    } else {
      assert.equal(targets.length, 1, `${site}: ${targets.join(" ")}`);
      assert.ok(targets[0]!.endsWith(expected), `${site}: ${targets[0]}`);
      assert.ok(!open.includes(first + i), site);
    }
  }
});

test("renders and calls of a local value use it, not a same-name type-only import", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "project");
  const file = "src/card.tsx";
  writeTree(root, {
    "package.json": '{"name":"probe","version":"1.0.0"}',
    "tsconfig.json": '{"compilerOptions":{"jsx":"preserve"},"include":["src"]}',
    "src/types.ts": "export interface Option { label: string }\n",
    [file]: `import { type Option } from "./types";
const Option = (props: Option) => null;
export const Card = () => <Option label="c" />;
export const invoke = () => Option({ label: "i" });
`,
  });
  const out = path.join(dir, "snapshot");
  const adapters = installed(t);
  const indexed = runEngine(t, ["index", "--root", root, "--out", out], adapters);
  assert.equal(indexed.status, 0, indexed.stderr);
  const validated = runEngine(t, ["validate", out, "--root", root], adapters);
  assert.equal(validated.status, 0, validated.stderr);

  const entities = readJsonl(path.join(out, "entities.jsonl"));
  const named = (name: string, kind: string) =>
    entities.find((entity) => entity.name === name && entity.kind === kind)?.key as
      string | undefined;
  const local = named("Option", "typescriptreact:constant");
  const imported = named("Option", "typescript:interface");
  const label = named("label", "typescript:property");
  const card = named("Card", "typescriptreact:constant");
  const invoke = named("invoke", "typescriptreact:constant");
  assert.ok(local && imported && label && card && invoke);
  const relations = readJsonl(path.join(out, "relations.jsonl"));
  const from = (key: string) =>
    relations
      .filter((relation) => relation.from === key)
      .map(({ rel, to, roles }) => ({ rel, to, roles }));
  assert.deepEqual(from(card), [
    { rel: "ref", to: local, roles: ["render"] },
    { rel: "ref", to: label, roles: [] },
  ]);
  assert.deepEqual(from(invoke), [
    { rel: "call", to: local, roles: undefined },
    { rel: "ref", to: local, roles: [] },
    { rel: "ref", to: label, roles: [] },
  ]);
  assert.deepEqual(from(local), [{ rel: "ref", to: imported, roles: [] }]);
});

test("intersection JSX keys survive sibling edits and report ambiguous ordinals", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "root");
  writeTree(root, {
    "package.json": '{"name":"probe","version":"1.0.0"}',
    "tsconfig.json": '{"compilerOptions":{"jsx":"preserve","strict":true},"include":["src"]}',
  });
  const adapters = installed(t);
  const run = (...args: string[]) => {
    const result = runEngine(t, args, adapters);
    assert.equal(result.status, 0, result.stderr);
  };
  const snapshot = (name: string, modes: string[], callbackParameter = "argument") => {
    const props = (mode: string) =>
      `{ mode: "${mode}"; onAction?: (${callbackParameter}: number) => void }`;
    const methods = modes.map((mode) => `Input(props: ${props(mode)}): null;`);
    const properties = modes.map((mode) => `{ Input: (props: ${props(mode)}) => null }`);
    const extraMethod = modes.length > 2 ? " Input(extra: number): null;" : "";
    const extraProperty = modes.length > 2 ? ' & { Input: (extra: { mode: "same" }) => null }' : "";
    writeTree(root, {
      "src/view.tsx": `declare namespace JSX { interface Element {} }
type Methods = (() => null) & { ${methods.join(" ")} };
type Properties = (() => null) & ${properties.join(" & ")};
const key = "Input";
type FallbackMethods = (() => null) & { Input(left: number): null; Input(right: number): null;${extraMethod} };
type FallbackProperties = (() => null) & { Input: (left: { mode: "same" }) => null } & {
  [key]: (right: {
    // The same signature written with different trivia and quotes.
    mode: 'same';
  }) => null
}${extraProperty};
declare const Methods: Methods, Properties: Properties;
export const a = <Methods.Input mode="a" />;
export const b = <Methods.Input mode="b" />;
export const p = <Properties.Input mode="a" />;
export const q = <Properties.Input mode="b" />;
`,
    });
    const out = path.join(dir, name);
    run("index", "--root", root, "--out", out, "--layers", "base,syntax");
    run("validate", out, "--root", root);
    return out;
  };
  const first = snapshot("first", ["a", "b"]);
  const entities = readJsonl(path.join(first, "entities.jsonl"));
  const fallbacks = entities.filter(
    ({ key, name }) =>
      name === "Input" && typeof key === "string" && /Fallback(?:Methods|Properties)#/.test(key),
  );
  assert.equal(fallbacks.length, 4);
  assert.ok(fallbacks.every(({ key_stability }) => key_stability === "positional"));
  const initialRender = readJsonl(path.join(first, "relations.jsonl")).filter(
    ({ roles }) => Array.isArray(roles) && roles.includes("render"),
  );
  assert.equal(initialRender.length, 4);
  for (const { to } of initialRender) {
    const target = entities.find(({ key }) => key === to);
    assert.ok(target);
    assert.equal(target.key_stability, undefined);
  }
  for (const [label, modes, argument] of [
    ["swap", ["b", "a"], "argument"],
    ["insert", ["c", "a", "b"], "argument"],
    ["rename", ["a", "b"], "renamed"],
  ] as const) {
    const second = snapshot(label, [...modes], argument);
    const diff = path.join(dir, `${label}-diff`);
    run("diff", first, second, "--out", diff);
    assert.deepEqual(
      readJsonl(path.join(diff, "relations.jsonl")).filter(
        ({ roles }) => Array.isArray(roles) && roles.includes("render"),
      ),
      [],
    );
    if (label === "insert") {
      const marked = readJsonl(path.join(diff, "entities.jsonl")).filter(
        (row) => row.change === "added" && row.key_stability === "positional",
      );
      assert.equal(marked.length, 2);
      assert.ok(marked.every(({ name }) => name === "Input"));
    }
  }
});

test("numbered properties keep their graph identity and flag unpaired diff rows", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "root");
  const source =
    "export const limits = { page: 20, page2: 30 };\n" +
    "export const retry = { page: 3 };\n" +
    "export const total = limits.page + retry.page;\n";
  writeTree(root, {
    "package.json": '{"name":"probe","version":"1.0.0"}',
    "tsconfig.json": '{"include":["src"]}',
    "src/config.ts": source,
  });
  const adapters = installed(t);
  const baselineAdapters = scratch(t);
  fs.symlinkSync(
    path.join(adapters, "gosanja-adapter-typescript"),
    path.join(baselineAdapters, "original"),
  );
  fs.writeFileSync(
    path.join(baselineAdapters, "gosanja-adapter-typescript"),
    `#!/bin/sh
set -eu
"$(dirname "$0")/original" "$@"
if [ "$1" = index ]; then
  while [ "$1" != --out ]; do shift; done
  file=$2/syntax.jsonl
  sed '/^{"row":"identity",/d' "$file" >"$file.filtered"
  mv "$file.filtered" "$file"
fi
`,
    { mode: 0o755 },
  );
  const run = (selected: string, ...args: string[]) => {
    const result = runEngine(t, args, selected);
    assert.equal(result.status, 0, result.stderr);
  };
  const snapshot = (name: string, selected: string) => {
    const out = path.join(dir, name);
    run(selected, "index", "--root", root, "--out", out, "--layers", "base,syntax");
    run(selected, "validate", out, "--root", root);
    return out;
  };
  const base = snapshot("base", baselineAdapters);
  const before = snapshot("before", adapters);
  const raw = new Map(readJsonl(path.join(base, "entities.jsonl")).map((r) => [r.key, r.name]));
  const rows = readJsonl(path.join(before, "entities.jsonl"));
  const properties = rows.filter((r) => r.name_src !== undefined);
  assert.deepEqual(properties.map((r) => r.name).sort(), ["page", "page", "page2"]);
  for (const row of properties) {
    assert.equal(row.name_src, "adapter:typescript/syntax");
    assert.equal(row.key_stability, "positional");
  }
  const projected = rows.map(({ name_src, key_stability: _stability, ...row }) => {
    if (name_src !== undefined) row.name = raw.get(row.key);
    return JSON.stringify(row) + "\n";
  });
  assert.equal(projected.join(""), fs.readFileSync(path.join(base, "entities.jsonl"), "utf8"));
  assert.deepEqual(
    fs.readFileSync(path.join(before, "relations.jsonl")),
    fs.readFileSync(path.join(base, "relations.jsonl")),
  );
  fs.writeFileSync(
    path.join(root, "src/config.ts"),
    "export const first = { page: 1 };\n" + source,
  );
  const after = snapshot("after", adapters);
  for (const [old, next, change] of [
    [before, after, "added"],
    [after, before, "removed"],
  ] as const) {
    const out = path.join(dir, change);
    run(adapters, "diff", old, next, "--out", out);
    const marked = readJsonl(path.join(out, "entities.jsonl")).filter(
      (r) => r.key_stability !== undefined,
    );
    assert.equal(marked.length, 1);
    assert.equal(marked[0]!.change, change);
    assert.equal(marked[0]!.name, "page");
    assert.equal(marked[0]!.key_stability, "positional");
    assert.match(String(marked[0]![change === "added" ? "new" : "old"]), /\/page2:$/);
  }
});

test("a root without any configuration is refused by the adapter and no snapshot is published", (t) => {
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

test("a Yarn workspace marked only by package.json requires explicit adapter selection", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "workspace");
  writeTree(root, {
    "package.json":
      '{"name":"workspace","packageManager":"yarn@4.9.1","workspaces":["packages/*"]}',
    "packages/app/package.json": '{"name":"app"}',
    "packages/app/jsconfig.json": '{"include":["src"]}',
    "packages/app/src/main.js": "export const answer = 1;\n",
  });
  const snapshot = path.join(dir, "snapshot");
  const adapters = installed(t);
  const args = ["index", "--root", root, "--out", snapshot];
  const automatic = runEngine(t, args, adapters);
  assert.equal(automatic.status, 2, automatic.stderr);
  assert.match(automatic.stderr, /no installed adapter has a marker file/);
  assert.equal(fs.existsSync(snapshot), false);
  const indexed = runEngine(t, [...args, "--adapter", "typescript"], adapters);
  assert.equal(indexed.status, 0, indexed.stderr);
  const validated = runEngine(t, ["validate", snapshot, "--root", root], adapters);
  assert.equal(validated.status, 0, validated.stderr);
  const [file] = readJsonl(path.join(snapshot, "files.jsonl"));
  assert.equal(file?.path, "packages/app/src/main.js");
  assert.deepEqual(file?.targets, ["tsconfig:packages/app/jsconfig.json"]);
});

test("same-length directive edits appear in file, function and anonymous closure diffs", (t) => {
  const root = scratch(t);
  const adapters = installed(t);
  const source = `'use client';
export function action() {
  'use server';
  const plain = () => 0;
  return () => { 'use server'; return plain(); };
}
`;
  const take = (text: string) => {
    writeTree(root, {
      "package.json": '{"name":"probe","version":"1.0.0"}',
      "tsconfig.json": '{"include":["*.ts"]}',
      "action.ts": text,
    });
    const out = path.join(scratch(t), "snapshot");
    const index = runEngine(
      t,
      ["index", "--root", root, "--out", out, "--layers", "base,syntax"],
      adapters,
    );
    assert.equal(index.status, 0, index.stderr);
    const validate = runEngine(t, ["validate", out, "--root", root], adapters);
    assert.equal(validate.status, 0, validate.stderr);
    return out;
  };

  const before = take(source);
  const after = take(source.replace(/use client|use server/g, "use custom"));
  const diff = path.join(scratch(t), "diff");
  const compared = runEngine(t, ["diff", before, after, "--out", diff], adapters);
  assert.equal(compared.status, 0, compared.stderr);
  assert.deepEqual(
    readJsonl(path.join(diff, "entities.jsonl")).map((row) => row.properties),
    [
      { directives: { old: ["use client"], new: ["use custom"] } },
      {
        directives: { old: ["use server"], new: ["use custom"] },
        closure_directives: { old: [[], ["use server"]], new: [[], ["use custom"]] },
      },
    ],
  );
});
