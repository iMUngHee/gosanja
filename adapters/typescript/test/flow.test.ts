// The facts of fixtures/ts-flow that NOTE.md derives by hand from the source, checked against
// the snapshot the engine publishes with this adapter. Rows are found by file, name and line,
// never by key. Positions are the snapshot's, UTF-8 bytes; NOTE.md gives both units.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { after, before, test } from "node:test";
import { compareBytes } from "../src/contract.ts";
import { copyFixture, engine, FIXTURES, LAUNCHER, readJson, readJsonl } from "./support/world.ts";

type Row = Record<string, unknown>;
interface Def {
  file: string;
  name: number[];
}

let dir: string;
let snapshot: string;
let entities: Row[];
let relations: Row[];
let gaps: Row[];
let syntax: Row[];

before(() => {
  dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "gosanja-ts-flow-")));
  const root = path.join(dir, "ts-flow");
  copyFixture("ts-flow", root);
  fs.mkdirSync(path.join(dir, "adapters"));
  fs.symlinkSync(LAUNCHER, path.join(dir, "adapters", "gosanja-adapter-typescript"));
  fs.mkdirSync(path.join(dir, "home"));
  snapshot = path.join(dir, "snapshot");
  const env = {
    PATH: `${path.dirname(process.execPath)}:/usr/bin:/bin`,
    HOME: path.join(dir, "home"),
    GOSANJA_ADAPTER_PATH: path.join(dir, "adapters"),
  };
  for (const args of [
    ["index", "--without-sources", "--root", root, "--out", snapshot],
    ["validate", snapshot, "--root", root],
  ]) {
    const run = spawnSync(engine(), args, { encoding: "utf8", env });
    assert.equal(run.status, 0, run.stderr);
  }
  entities = readJsonl(path.join(snapshot, "entities.jsonl"));
  relations = readJsonl(path.join(snapshot, "relations.jsonl"));
  gaps = readJsonl(path.join(snapshot, "gaps.jsonl"));
  syntax = readJsonl(path.join(snapshot, "syntax.jsonl"));
});

after(() => fs.rmSync(dir, { recursive: true, force: true }));

/** The key of the entity defined in `file` with `name` whose name token is on `line`. */
function at(file: string, name: string, line: number): string {
  const found = entities.filter((row) => {
    const def = row.def as Def | undefined;
    return row.name === name && def?.file === file && def.name[0] === line;
  });
  assert.equal(found.length, 1, `${file}:${line} ${name}: ${found.length} entities`);
  return found[0]!.key as string;
}

/** The key of the collision group `name` whose members are defined in `file`. */
function group(file: string, name: string): string {
  const members = entities.filter(
    (row) =>
      row.name === name &&
      (row.def as Def | undefined)?.file === file &&
      row.member_of !== undefined,
  );
  assert.ok(members.length > 1, `${file} ${name} is no collision group`);
  return members[0]!.member_of as string;
}

function calls(from: string, to: string): number[][] {
  const row = relations.find((r) => r.rel === "call" && r.from === from && r.to === to);
  assert.ok(row !== undefined, `no call ${from} -> ${to}`);
  assert.equal(row.resolution, "declared");
  assert.equal(row.mechanism, "unknown");
  return (row.evidence as { line: number; col: number }[]).map((e) => [e.line, e.col]);
}

const F = "src/flow.ts";
const S = "src/shapes.ts";
const L = "packages/lib/src/index.ts";
const IMPORTS = "src/imports.test.ts";
const REQUIRE_EQUALS = "src/require.spec.cts";
const REQUIRE_JS = "src/__tests__/imports.cjs";
const BADGE = "src/Badge.svelte";
const COMMONJS = "src/commonjs.cjs";
const FILES = [
  L,
  BADGE,
  REQUIRE_JS,
  COMMONJS,
  F,
  IMPORTS,
  "src/legacy.js",
  REQUIRE_EQUALS,
  S,
  "src/view.tsx",
  "src/widget.jsx",
];

test("the snapshot equals the checked-in golden byte for byte", () => {
  const expected = path.join(FIXTURES, "ts-flow", "expected");
  assert.deepEqual(fs.readdirSync(snapshot).sort(), fs.readdirSync(expected).sort());
  for (const file of fs.readdirSync(expected)) {
    assert.equal(
      fs.readFileSync(path.join(snapshot, file), "utf8"),
      fs.readFileSync(path.join(expected, file), "utf8"),
      `${file} differs from fixtures/ts-flow/expected; regenerate with fixtures/regenerate.sh ts-flow`,
    );
  }
});

test("local JSX targets use byte columns and retain the call inside the element", () => {
  const key = at("src/view.tsx", "LocalView", 22);
  const row = syntax.find((row) => row.key === key);
  assert.ok(row);
  const nodes = row.outline as { k: string; children?: unknown[] }[];
  assert.deepEqual(
    nodes.map((node) => node.k),
    ["closure", "closure", "closure", "exit"],
  );
  const target = [23, 8, 23, 13];
  assert.deepEqual(nodes[3]!.children, [
    {
      k: "jsx",
      range: [28, 19, 28, 50],
      tag: [28, 20, 28, 25],
      target,
      children: [{ k: "call", range: [28, 27, 28, 41], callee: [28, 27, 28, 32] }],
    },
    { k: "jsx", range: [28, 50, 28, 59], tag: [28, 51, 28, 56], target },
  ]);
  assert.deepEqual(calls(key, at(F, "count", 6)), [[28, 27]]);
});

test("the manifest has base, syntax and build present and calls absent", () => {
  const manifest = readJson(path.join(snapshot, "manifest.json")) as {
    scopes: { layers: Record<string, string> }[];
  };
  assert.deepEqual(manifest.scopes[0]!.layers, {
    base: "present",
    syntax: "present",
    calls: "absent",
    build: "present",
  });
});

test("targets are the two configs, and each document is in its own project's", () => {
  const targets = readJsonl(path.join(snapshot, "targets.jsonl"));
  assert.deepEqual(
    targets.map((row) => [row.name, row.kind]),
    [
      ["packages/lib/tsconfig.json", "project"],
      ["tsconfig.json", "project"],
    ],
  );
  const nameOf = new Map(targets.map((row) => [row["key"] as string, row.name]));
  const files = readJsonl(path.join(snapshot, "files.jsonl")).map((row) => [
    row.path,
    (row.targets as string[]).map((target) => nameOf.get(target)),
  ]);
  assert.deepEqual(
    files,
    FILES.map((file) => [file, [file === L ? "packages/lib/tsconfig.json" : "tsconfig.json"]]),
  );
});

test("documents: the configured source files and no import-only file", () => {
  const files = readJsonl(path.join(snapshot, "files.jsonl")).map((row) => row.path);
  assert.deepEqual(files, FILES);
  assert.ok(!entities.some((row) => row.name === "onlyImported"));
  const externals = readJsonl(path.join(snapshot, "externals.jsonl"));
  assert.ok(
    externals.some((row) =>
      (row.symbol as string).endsWith("extra/`only-imported.ts`/onlyImported()."),
    ),
  );
});

test("the files named as tests and their definitions inherit the file mark", () => {
  const expected = [REQUIRE_JS, IMPORTS, REQUIRE_EQUALS];
  const files = readJsonl(path.join(snapshot, "files.jsonl"));
  assert.deepEqual(
    files.filter((row) => row.test === "file").map((row) => row.path),
    expected,
  );
  for (const row of entities) {
    const def = row.def as Def | undefined;
    if (def === undefined) continue;
    assert.equal(row.test, expected.includes(def.file) ? "file" : undefined, String(row.name));
  }
});

test("import references cover exactly the written names, with ordinary references kept", () => {
  const expected = [
    [REQUIRE_JS, 0, 8, 0, 14],
    [REQUIRE_JS, 0, 16, 0, 22],
    [IMPORTS, 0, 7, 0, 16],
    [IMPORTS, 0, 20, 0, 25],
    [IMPORTS, 0, 27, 0, 34],
    [IMPORTS, 0, 38, 0, 43],
    [IMPORTS, 0, 50, 0, 55],
    [IMPORTS, 1, 12, 1, 18],
    [IMPORTS, 2, 14, 2, 19],
    [IMPORTS, 3, 9, 3, 14],
    [IMPORTS, 3, 16, 3, 23],
    [IMPORTS, 3, 27, 3, 32],
    [IMPORTS, 4, 12, 4, 21],
    [REQUIRE_EQUALS, 0, 7, 0, 13],
  ];
  const files = [REQUIRE_JS, IMPORTS, REQUIRE_EQUALS];
  const marked: typeof expected = [];
  const plain: typeof expected = [];
  for (const row of relations) {
    if (row.rel !== "ref") continue;
    const sites = (row.sites as [string, number, number, number, number][]).filter(([file]) =>
      files.includes(file),
    );
    if (sites.length === 0) continue;
    if ((row.roles as string[]).includes("import")) {
      assert.deepEqual(row.syntax_import_sites, sites);
      marked.push(...sites);
    } else {
      plain.push(...sites);
    }
  }
  assert.deepEqual(marked.sort(), expected.sort());
  for (const site of [
    [IMPORTS, 5, 14, 5, 27], // export * module path
    [IMPORTS, 6, 9, 6, 14], // export without a module path
    [IMPORTS, 7, 7, 7, 20], // side-effect import
    [IMPORTS, 9, 75, 9, 80], // use of an imported name
    [IMPORTS, 11, 39, 11, 52], // dynamic import
    [REQUIRE_JS, 0, 43, 0, 60], // require module path
    [REQUIRE_JS, 2, 25, 2, 31], // use of the CommonJS alias
  ]) {
    assert.ok(
      plain.some((actual) => JSON.stringify(actual) === JSON.stringify(site)),
      String(site),
    );
  }
});

test("calls after an astral character are at their UTF-8 byte columns", () => {
  assert.deepEqual(calls(at(F, "emoji", 10), at(F, "count", 6)), [
    [11, 9],
    [11, 29],
  ]);
});

test("the declared calls NOTE.md lists, with their sites", () => {
  const flow = at(F, "flow", 31);
  const count = at(F, "count", 6);
  assert.deepEqual(calls(at(F, "twiceTop", 14), count), [[14, 47]]);
  assert.deepEqual(calls(at(F, "table", 16), count), [[16, 30]]);
  assert.deepEqual(calls(flow, at(L, "scale", 0)), [[34, 11]]);
  assert.deepEqual(calls(flow, count), [
    [36, 12],
    [44, 26],
    [44, 42],
    [75, 31],
    [77, 11],
    [81, 13],
  ]);
  assert.deepEqual(calls(flow, group(S, "tally")), [
    [38, 12],
    [90, 15],
  ]);
  assert.deepEqual(calls(flow, at(S, "read", 62)), [[71, 14]]);
  assert.deepEqual(calls(flow, at(L, "<constructor>", 8)), [
    [72, 15],
    [72, 40],
  ]);
  assert.deepEqual(calls(flow, at(S, "ns", 0)), [[73, 11]]);
  assert.deepEqual(calls(flow, at(F, "tag", 18)), [[73, 18]]);
  assert.deepEqual(calls(flow, at("src/legacy.js", "legacyTotal", 2)), [[74, 11]]);
  assert.deepEqual(calls(flow, at(F, "make", 22)), [[85, 11]]);
  assert.deepEqual(calls(flow, at(F, "later", 94)), [[90, 34]]);
  assert.deepEqual(calls(flow, at(F, "source", 26)), [[62, 27]]);
  assert.deepEqual(calls(at(S, "read", 62), at(S, "describe", 43)), [[63, 17]]);
  assert.deepEqual(calls(at(S, "<get>double", 74), at(S, "read", 62)), [[75, 16]]);
  assert.deepEqual(calls(at(S, "size", 84), group(S, "tally")), [[84, 9]]);
  assert.deepEqual(calls(at(L, "<constructor>", 8), at(L, "scale", 0)), [[9, 17]]);
  assert.deepEqual(calls(at("src/view.tsx", "View", 6), count), [[7, 17]]);
  assert.deepEqual(calls(at("src/widget.jsx", "Widget", 2), at("src/widget.jsx", "label", 6)), [
    [3, 17],
  ]);
});

test("a call to a definition the index does not hold reaches the external", () => {
  const flow = at(F, "flow", 31);
  const row = relations.find(
    (r) => r.rel === "call" && r.from === flow && (r.to as string).endsWith("onlyImported()."),
  );
  assert.deepEqual(
    (row?.evidence as { line: number; col: number }[]).map((e) => [e.line, e.col]),
    [[47, 13]],
  );
});

test("default and base constructor calls are distinct from JSX tags and namespaces", () => {
  const panel = at("src/view.tsx", "Panel", 2);
  assert.ok(!relations.some((r) => r.rel === "call" && r.to === panel), "a JSX tag became a call");
  assert.deepEqual(calls(at(F, "flow", 31), at(S, "Plain", 83)), [[72, 61]]);
  assert.deepEqual(calls(at(S, "makePlain", 87), at(S, "Plain", 83)), [[88, 13]]);
  assert.deepEqual(calls(at(S, "<constructor>", 57), at(S, "<constructor>", 39)), [[58, 4]]);
  assert.ok(!relations.some((r) => r.rel === "call" && r.to === at(S, "ns", 4)));
  assert.ok(!relations.some((r) => r.rel === "call" && r.from === at(S, "Plain", 83)));
  assert.ok(
    !relations.some(
      (r) => r.rel === "call" && r.from === at(F, "flow", 31) && r.to === at(S, "Gauge", 51),
    ),
  );
});

test("only the opening Panel references render the component", () => {
  const panel = at("src/view.tsx", "Panel", 2);
  for (const [file, name, definitionLine, tagLine, open, close] of [
    ["src/view.tsx", "View", 6, 7, 10, 33],
    ["src/widget.jsx", "Widget", 2, 3, 10, 27],
  ] as const) {
    const from = at(file, name, definitionLine);
    const references = relations.filter(
      (row) => row.rel === "ref" && row.from === from && row.to === panel,
    );
    assert.deepEqual(
      references.map((row) => [row.roles, row.sites]),
      [
        [["render"], [[file, tagLine, open, tagLine, open + 5]]],
        [[], [[file, tagLine, close, tagLine, close + 5]]],
      ],
    );
  }
});

test("a shared tag name renders the function and retains the interface reference", () => {
  const file = "src/view.tsx";
  const owner = at(file, "TwinView", 18);
  const references = relations.filter((row) => row.rel === "ref" && row.from === owner);
  const site = [file, 19, 10, 19, 14];
  assert.deepEqual(
    references.map(({ to, roles, sites }) => [to, roles, sites]),
    [
      [at(file, "Twin", 10), [], [site]],
      [at(file, "Twin", 14), ["render"], [site]],
    ],
  );
});

test("the open-call gaps NOTE.md lists, and no other", () => {
  const open = gaps
    .filter((g) => g.gap === "open-call")
    .map((g) => `${g.file as string} ${JSON.stringify(g.range)}`)
    .sort();
  assert.deepEqual(
    open,
    [
      `${REQUIRE_JS} [0,35,0,42]`,
      `${F} [84,40,84,43]`,
      `${F} [85,11,85,20]`,
      `${F} [85,23,85,38]`,
      `${F} [85,41,85,52]`,
      `${F} [86,11,86,49]`,
      `${F} [87,11,87,57]`,
      `${F} [88,11,88,30]`,
    ].sort(),
  );
});

function facts(key: string): Row {
  const row = syntax.find((r) => r.key === key);
  assert.ok(row !== undefined, `no syntax row for ${key}`);
  const { key: _key, src: _src, outline: _outline, ...rest } = row;
  return rest;
}

test("written facts of the definitions in NOTE.md", () => {
  assert.deepEqual(facts(at(F, "twiceTop", 14)), { visibility: "export", qualifiers: ["const"] });
  assert.deepEqual(facts(at(F, "source", 26)), { qualifiers: ["async", "*"] });
  assert.deepEqual(facts(at(F, "flow", 31)), { visibility: "export", qualifiers: ["async"] });
  assert.deepEqual(facts(at(S, "BUILD", 22)), { qualifiers: ["declare", "const"] });
  assert.deepEqual(facts(at(S, "counter", 24)), { visibility: "export", qualifiers: ["let"] });
  assert.deepEqual(facts(at(S, "Base", 36)), { visibility: "export", qualifiers: ["abstract"] });
  assert.deepEqual(facts(at(S, "level", 37)), { visibility: "protected" });
  assert.deepEqual(facts(at(S, "area", 47)), { qualifiers: ["abstract"] });
  assert.deepEqual(facts(at(S, "Gauge", 51)), {
    visibility: "export",
    attributes: ["registry.tag"],
  });
  assert.deepEqual(facts(at(S, "#secret", 52)), {});
  assert.deepEqual(facts(at(S, "unit", 53)), { qualifiers: ["static", "readonly"] });
  assert.deepEqual(facts(at(S, "label", 54)), { qualifiers: ["accessor"] });
  assert.deepEqual(facts(at(S, "read", 62)), { attributes: ["memo"] });
  assert.deepEqual(facts(at(S, "describe", 66)), { qualifiers: ["override"] });
  assert.deepEqual(facts(at(S, "<get>double", 74)), { qualifiers: ["get"] });
  assert.deepEqual(facts(at(S, "<set>double", 78)), { qualifiers: ["set"] });
  assert.deepEqual(facts(at(S, "makePlain", 87)), {
    visibility: "export",
    qualifiers: ["default"],
  });
  assert.deepEqual(facts(at("src/legacy.js", "seed", 0)), { qualifiers: ["var"] });
  assert.deepEqual(facts(at(L, "<constructor>", 8)), {});
});

test("bodies start at decorators, and constructors are anchored at their keyword", () => {
  const gauge = entities.find((row) => row.key === at(S, "Gauge", 51))!;
  assert.deepEqual((gauge.def as { body: number[] }).body.slice(0, 2), [50, 0]);
  const read = entities.find((row) => row.key === at(S, "read", 62))!;
  assert.deepEqual((read.def as { body: number[] }).body.slice(0, 2), [61, 2]);
  for (const [file, line] of [
    [S, 39],
    [S, 57],
    [L, 8],
  ] as const) {
    const ctor = entities.find((row) => row.key === at(file, "<constructor>", line))!;
    assert.deepEqual((ctor.def as Def).name, [line, 2, line, 13]);
  }
});

test("no rows for object-literal members, type-literal members, parameters or the nameless default", () => {
  const named = (name: string) =>
    entities.filter((row) => row.name === name).map((row) => row.key as string);
  for (const key of [...named("first"), ...named("run"), ...named("children")]) {
    assert.ok(!syntax.some((row) => row.key === key), `${key} has a syntax row`);
  }
  // The nameless default export of legacy.js has no definition, so no row can name it; its
  // body is a closure in the module's outline.
  assert.ok(
    !entities.some(
      (row) =>
        (row.def as Def | undefined)?.file === "src/legacy.js" && (row.def as Def).name[0] === 10,
    ),
  );
});

interface Node {
  k: string;
  detail?: string;
  range: number[];
  callee?: number[];
  target?: number[];
  children?: Node[];
}

function outline(key: string): Node[] {
  return (syntax.find((row) => row.key === key)?.outline as Node[] | undefined) ?? [];
}

function shape(nodes: Node[]): string[] {
  return nodes.map((node) => `${node.k}${node.detail ? `:${node.detail}` : ""}@${node.range[0]}`);
}

test("the calls of twice and local name closures in the same outline", () => {
  const stack = [...outline(at(F, "flow", 31))];
  const targets: [number[], number[]][] = [];
  while (stack.length > 0) {
    const node = stack.shift()!;
    if (node.target !== undefined) targets.push([node.callee!, node.target]);
    stack.unshift(...(node.children ?? []));
  }
  assert.deepEqual(targets, [
    [
      [84, 11, 84, 16],
      [75, 8, 75, 13],
    ],
    [
      [84, 22, 84, 27],
      [76, 11, 76, 16],
    ],
  ]);
});

test("the outline of flow in source order", () => {
  const nodes = outline(at(F, "flow", 31));
  const top = shape(nodes).filter(
    (entry) => !entry.startsWith("call") && !entry.startsWith("await"),
  );
  assert.deepEqual(top, [
    "branch:if@33",
    "branch:switch@40",
    "branch:try@46",
    "loop:for@53",
    "loop:for-in@56",
    "loop:for-of@59",
    "loop:for-await@62",
    "loop:while@65",
    "loop:do@68",
    "branch:??@71",
    "closure@75",
    "closure@76",
    "closure@80",
    "branch:&&@90",
    "exit:return@91",
  ]);
  const ifs = nodes.find((node) => node.detail === "if")!;
  assert.deepEqual(shape(ifs.children!).slice(-2), ["arm:then@33", "arm:else@35"]);
  const tries = nodes.find((node) => node.detail === "try")!;
  assert.deepEqual(shape(tries.children!), ["arm:try@46", "arm:catch@48", "arm:finally@50"]);
  const conditional = JSON.stringify(nodes.find((node) => node.detail === "switch"));
  assert.match(conditional, /"k":"branch","detail":"conditional"/);
  assert.match(JSON.stringify(nodes), /"k":"exit","detail":"throw"/);
  assert.match(JSON.stringify(nodes), /"k":"exit","detail":"continue"/);
  assert.match(JSON.stringify(nodes), /"k":"exit","detail":"break"/);
});

test("yield and yield* are suspension points of source", () => {
  assert.deepEqual(shape(outline(at(F, "source", 26))), ["await:yield@27", "await:yield*@28"]);
});

test("twiceTop's outline is its arrow's body, table's its initialiser, Plain.size's its initialiser", () => {
  assert.deepEqual(shape(outline(at(F, "twiceTop", 14))), ["call@14"]);
  assert.deepEqual(shape(outline(at(F, "table", 16))), ["call@16"]);
  assert.deepEqual(shape(outline(at(S, "size", 84))), ["call@84"]);
  assert.deepEqual(shape(outline(at(F, "make", 22))), ["exit:return@23"]);
  assert.deepEqual(shape(outline(at(F, "make", 22))[0]!.children!), ["closure@23"]);
  assert.deepEqual(shape(outline(at(S, "registry", 30))), ["closure@31"]);
});

function rowOf(key: string): Row {
  const row = syntax.find((candidate) => candidate.key === key);
  assert.ok(row !== undefined, `no syntax row for ${key}`);
  return row;
}

test("each file's module has a row whose outline is its top-level code", () => {
  const modules = FILES.map((file) => at(file, path.basename(file), 0)).sort(compareBytes);
  assert.deepEqual(
    syntax.map((row) => row.key as string).filter((key) => key.endsWith("`/")),
    modules,
  );
  const legacy = at("src/legacy.js", "legacy.js", 0);
  const requireJs = at(REQUIRE_JS, "imports.cjs", 0);
  const badge = at(BADGE, "Badge.svelte", 0);
  const withCode = [legacy, requireJs, badge];
  for (const key of modules.filter((key) => !withCode.includes(key))) {
    assert.deepEqual(rowOf(key).outline, [], key);
  }
  assert.deepEqual(rowOf(badge).outline, [{ k: "opaque", range: [4, 0, 4, 19] }]);
  assert.deepEqual(rowOf(requireJs).outline, [
    { k: "call", range: [0, 35, 0, 61], callee: [0, 35, 0, 42] },
  ]);
  assert.deepEqual(rowOf(legacy).outline, [
    {
      k: "closure",
      range: [10, 0, 12, 1],
      children: [
        {
          k: "exit",
          detail: "return",
          range: [11, 2, 11, 25],
          children: [{ k: "call", range: [11, 9, 11, 24], callee: [11, 9, 11, 20] }],
        },
      ],
    },
  ]);
  assert.deepEqual(calls(legacy, at("src/legacy.js", "legacyTotal", 2)), [[11, 9]]);
});

test("a class or namespace whose members all have rows has an empty outline, decorators included", () => {
  for (const key of [
    at(S, "Base", 36),
    at(S, "Gauge", 51),
    at(S, "Plain", 83),
    at(S, "ns", 4),
    at(L, "Meter", 5),
  ]) {
    assert.deepEqual(rowOf(key).outline, [], key);
  }
  // Gauge's decorator, `@registry.tag("gauge")` on line 50, is an attribute: no call, no gap.
  const onLine50 = (sites: unknown) =>
    ((sites ?? []) as { file: string; line: number }[]).some(
      (site) => site.file === S && site.line === 50,
    );
  assert.ok(!relations.some((row) => row.rel === "call" && onLine50(row.evidence)));
  assert.ok(!gaps.some((row) => row.file === S && (row.range as number[] | undefined)?.[0] === 50));
});

test("an import alone does not give the file a project input or a document", () => {
  assert.deepEqual(
    gaps.filter((gap) => gap.code === "unobserved-source").map((gap) => gap.file),
    ["extra/only-imported.ts"],
  );
});

test("a component that does not compile is a gap, and the other one is a document", () => {
  assert.deepEqual(
    gaps.filter((gap) => gap.code === "component-transform-failed").map((gap) => gap.file),
    ["src/Broken.svelte"],
  );
});
