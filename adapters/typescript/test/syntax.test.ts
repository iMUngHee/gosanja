// The syntax layer's edges: files it skips, outlines it withholds, and how it follows the base.

import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
import { pathToFileURL } from "node:url";
import ts from "typescript";
import { create, toBinary } from "@bufbuild/protobuf";
import {
  DocumentSchema,
  IndexSchema,
  MetadataSchema,
  OccurrenceSchema,
  PositionEncoding,
  SymbolRole,
  ToolInfoSchema,
} from "@scip-code/scip";
import { INDEXER_VERSION } from "../src/indexer.ts";
import { identityFacts } from "../src/syntax/identities.ts";
import { MAX_DEPTH, syntaxLayer } from "../src/syntax/layer.ts";
import type { OutlineNode } from "../src/syntax/outline.ts";
import { IndexedDocument, type Range } from "../src/syntax/positions.ts";
import type { RenderSite } from "../src/syntax/renders.ts";
import {
  index,
  PINNED_INDEXER,
  readJsonl,
  schemaErrors,
  scratch,
  stubIndexer,
  writeTree,
} from "./support/world.ts";

const PACKAGE = '{"name":"probe","version":"1.0.0"}';

function project(t: Parameters<typeof scratch>[0], files: Record<string, string>): string {
  const root = path.join(scratch(t), "root");
  writeTree(root, {
    "package.json": PACKAGE,
    "tsconfig.json": JSON.stringify({ compilerOptions: { allowJs: true }, include: ["src"] }),
    ...files,
  });
  return root;
}

function rows(out: string): Record<string, unknown>[] {
  return readJsonl(path.join(out, "syntax.jsonl"));
}

function rowAt(out: string, line: number, col: number): Record<string, unknown> | undefined {
  return rows(out).find((row) => {
    const anchor = row.anchor as { line: number; col: number };
    return anchor.line === line && anchor.col === col;
  });
}

test("every row the layer writes is valid against its schema", (t) => {
  const root = project(t, {
    "src/a.ts":
      "export function f(x: number) { if (x) { return g(); } }\nfunction g() { return 1; }\n",
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  for (const row of rows(indexed.out)) {
    assert.deepEqual(schemaErrors("syntax-fact.schema.json", row), [], JSON.stringify(row));
  }
});

test("render rows carry open component tags in TSX, JSX and JavaScript", (t) => {
  const root = project(t, {
    "tsconfig.json": JSON.stringify({
      compilerOptions: { allowJs: true, jsx: "preserve" },
      include: ["src"],
    }),
    "src/components.ts": [
      "export function Card<T>({ children }: { children?: T }) { return children; }",
      "export const group = { part: Card };",
      'declare global { namespace JSX { interface IntrinsicElements { div: {}; "foo-bar": {}; "svg:path": {}; } } }',
      "",
    ].join("\n"),
    "src/view.tsx": [
      'import { Card, group } from "./components.js";',
      "export function View(React: { createElement: (component: unknown) => void }, jsx: typeof React.createElement) {",
      "  React.createElement(Card); jsx(Card);",
      "  return <>",
      "    <Card<number> />",
      "    <Card>text</Card>",
      "    <group.part />",
      "    <div /><foo-bar /><svg:path />",
      "  </>;",
      "}",
      "",
    ].join("\n"),
    "src/view-jsx.jsx":
      'import { Card } from "./components.js";\nexport const View = () => <Card />;\n',
    "src/view-js.js":
      'import { Card } from "./components.js";\nexport const View = () => <Card />;\n',
  });
  const indexed = index(t, root, "base,syntax");
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const renders = rows(indexed.out).filter((row) => row.row === "renders");
  const card = (range: Range) => ({
    range,
    symbol: "scip-typescript npm probe 1.0.0 src/`components.ts`/Card().",
  });
  assert.deepEqual(renders, [
    { row: "renders", file: "src/view-js.js", sites: [card([1, 27, 1, 31])] },
    { row: "renders", file: "src/view-jsx.jsx", sites: [card([1, 27, 1, 31])] },
    {
      row: "renders",
      file: "src/view.tsx",
      sites: [
        card([4, 5, 4, 9]),
        card([5, 5, 5, 9]),
        {
          range: [6, 11, 6, 15],
          symbol: "scip-typescript npm probe 1.0.0 src/`components.ts`/part0:",
        },
      ],
    },
  ]);
  for (const row of renders)
    assert.deepEqual(schemaErrors("syntax-fact.schema.json", row), [], JSON.stringify(row));
});

test("render targets select the value declaration and retain classes", (t) => {
  const root = project(t, {
    "tsconfig.json":
      '{"compilerOptions":{"jsx":"preserve","moduleResolution":"bundler","module":"esnext"},"include":["src"]}',
    "src/components.ts": [
      "export interface Twin { value: string }",
      "export function Twin() { return null; }",
      "export class Klass {}",
      "export interface InterfaceOnly { value: string }",
      "export type TypeOnly = { value: string };",
      "export const Value = () => null;",
    ].join("\n"),
    "node_modules/react-probe/package.json":
      '{"name":"react-probe","version":"2.0.0","types":"index.d.ts"}',
    "node_modules/react-probe/index.d.ts": [
      "export type PackageCard = { value: string };",
      "export declare const PackageCard: () => null;",
      "export declare class PackageClass {}",
    ].join("\n"),
    "src/view.tsx": [
      'import { Twin, Klass, InterfaceOnly, TypeOnly, Value } from "./components.js";',
      'import type { Klass as TypeClass } from "./components.js";',
      'import type * as Types from "./components.js";',
      'import { PackageCard, PackageClass } from "react-probe";',
      "export const View = () => <><Twin/><Klass/><InterfaceOnly/><TypeOnly/><Value/><TypeClass/><Types.Klass/><PackageCard/><PackageClass/></>;",
    ].join("\n"),
  });
  const indexed = index(t, root, "base,syntax");
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const row = rows(indexed.out).find((row) => row.row === "renders");
  const sites = row?.sites as RenderSite[];
  assert.deepEqual(
    sites.map(({ symbol }) => symbol),
    [
      "scip-typescript npm probe 1.0.0 src/`components.ts`/Twin().",
      "scip-typescript npm probe 1.0.0 src/`components.ts`/Klass#",
      "scip-typescript npm probe 1.0.0 src/`components.ts`/Value.",
      "scip-typescript npm react-probe 2.0.0 `index.d.ts`/PackageCard.",
      "scip-typescript npm react-probe 2.0.0 `index.d.ts`/PackageClass#",
    ],
  );
  const base = index(t, root, "base");
  assert.deepEqual(
    fs.readFileSync(path.join(indexed.out, "index.scip")),
    fs.readFileSync(path.join(base.out, "index.scip")),
  );
});

test("render targets retain readable union members and callable aliases", (t) => {
  const root = project(t, {
    "tsconfig.json": '{"compilerOptions":{"jsx":"preserve","module":"node16"},"include":["src"]}',
    "src/legacy.cts": "function Callable() { return null; }\nexport = Callable;",
    "src/union.tsx": [
      'import * as Callable from "./legacy.cjs";',
      "type View = () => null;",
      "class Second { get Card(): View { return () => null; } set Card(value: View) {} }",
      "class First { set Card(value: View) {} get Card(): View { return () => null; } }",
      "declare const group: Second | First;",
      "declare const first: First;",
      "export const Page = () => <><group.Card/><first.Card/><Callable/></>;",
    ].join("\n"),
  });
  const indexed = index(t, root, "base,syntax");
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  assert.deepEqual(
    rows(indexed.out).filter((row) => row.row === "renders"),
    [
      {
        row: "renders",
        file: "src/union.tsx",
        sites: [
          ...["First", "Second"].map((name) => ({
            range: [6, 35, 6, 39],
            symbol: `scip-typescript npm probe 1.0.0 src/\`union.tsx\`/${name}#\`<get>Card\`().`,
          })),
          {
            range: [6, 48, 6, 52],
            symbol: "scip-typescript npm probe 1.0.0 src/`union.tsx`/First#`<get>Card`().",
          },
          {
            range: [6, 55, 6, 63],
            symbol: "scip-typescript npm probe 1.0.0 src/`legacy.cts`/Callable().",
          },
        ],
      },
    ],
  );
});

test("a render observation releases the indexer's symbol lookup after the tag", (t) => {
  const root = project(t, {
    "tsconfig.json": '{"compilerOptions":{"jsx":"preserve"},"include":["src"]}',
    "src/view.tsx": "export function Card() { return null; }\nexport const View = () => <Card />;",
  });
  const indexer = path.join(scratch(t), "check-observer.mjs");
  const moduleUrl = (file: string) => JSON.stringify(pathToFileURL(file).href);
  fs.writeFileSync(
    indexer,
    `
    import { FileIndexer } from ${moduleUrl(path.join(path.dirname(PINNED_INDEXER), "FileIndexer.js"))};
    import { main } from ${moduleUrl(PINNED_INDEXER)};
    const visit = FileIndexer.prototype.visitSymbolOccurrence;
    FileIndexer.prototype.visitSymbolOccurrence = function (...args) {
      visit.apply(this, args);
      if (Object.hasOwn(this, "scipSymbol")) process.exitCode = 1;
    };
    main();
  `,
  );
  const indexed = index(t, root, "base,syntax", indexer);
  assert.equal(indexed.result.layers.base?.status, "ok", indexed.stderr);
  assert.ok(rows(indexed.out).some((row) => row.row === "renders"));
});

test("render observations finish after each referenced project writes its index", (t) => {
  const names = ["first", "second", "third"];
  const root = project(t, {
    "tsconfig.json": JSON.stringify({
      files: [],
      references: names.map((name) => ({ path: "./" + name })),
    }),
    ...Object.fromEntries(
      names.flatMap((name) => [
        [
          `${name}/tsconfig.json`,
          '{"compilerOptions":{"composite":true,"jsx":"preserve"},"files":["view.tsx"]}',
        ],
        [
          `${name}/view.tsx`,
          "interface Card {}\nfunction Card() { return null; }\nexport const View = () => <Card />;",
        ],
      ]),
    ),
  });
  const dir = scratch(t);
  const indexer = path.join(dir, "check-projects.mjs");
  const record = path.join(dir, "events.json");
  const moduleUrl = (file: string) => JSON.stringify(pathToFileURL(file).href);
  const indexWithObservation = (fail: boolean) => {
    fs.writeFileSync(
      indexer,
      `
    import { writeFileSync } from "node:fs";
    import { ProjectIndexer } from ${moduleUrl(path.join(path.dirname(PINNED_INDEXER), "ProjectIndexer.js"))};
    import { main } from ${moduleUrl(PINNED_INDEXER)};
    const events = [];
    let projects = 0;
    const index = ProjectIndexer.prototype.index;
    ProjectIndexer.prototype.index = function () {
      const project = ++projects;
      const write = this.options.writeIndex;
      this.options.writeIndex = (document) => {
        write(document);
        events.push("write");
      };
      const getAlias = this.checker.getTypeOnlyAliasDeclaration;
      this.checker.getTypeOnlyAliasDeclaration = (symbol) => {
        events.push("select");
        if (${fail} && project === 2) throw new Error("selection probe");
        return getAlias(symbol);
      };
      index.call(this);
      events.push("return");
    };
    process.once("exit", () => writeFileSync(${JSON.stringify(record)}, JSON.stringify(events)));
    main();
  `,
    );
    return index(t, root, "base,syntax", indexer);
  };
  const indexed = indexWithObservation(false);
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  assert.deepEqual(
    JSON.parse(fs.readFileSync(record, "utf8")),
    names.flatMap(() => ["write", "select", "return"]),
  );
  assert.deepEqual(
    rows(indexed.out)
      .filter((row) => row.row === "renders")
      .map((row) => row.file),
    names.map((name) => `${name}/view.tsx`),
  );
  const broken = indexWithObservation(true);
  assert.equal(broken.result.layers.base?.status, "ok");
  assert.deepEqual(broken.result.layers.base, indexed.result.layers.base);
  assert.deepEqual(broken.result.layers.syntax, {
    status: "failed",
    diagnostics: [{ code: "adapter-invariant" }],
  });
  assert.match(broken.stderr, /render values could not be read/);
  assert.deepEqual(JSON.parse(fs.readFileSync(record, "utf8")), [
    "write",
    "select",
    "return",
    "write",
    "select",
    "return",
    "write",
    "return",
  ]);
  assert.deepEqual(
    fs.readFileSync(path.join(indexed.out, "index.scip")),
    fs.readFileSync(path.join(broken.out, "index.scip")),
  );
});

test("render tokens require exact global non-definition occurrences", (t) => {
  const file = "view.tsx";
  const symbol = "scip-typescript npm probe 1.0.0 components/Card().";
  const other = "scip-typescript npm probe 1.0.0 components/Other#";
  const occurrence = (range: number[], target = symbol, symbolRoles = 0) =>
    create(OccurrenceSchema, { range, symbol: target, symbolRoles });
  const root = scratch(t);
  const documents = [
    {
      rel: file,
      text: [
        "<None />",
        "<Partial />",
        "<Def />",
        "<Local />",
        "<Good />",
        "<WrongTarget />",
        "<AlsoGood />",
      ].join(";\n"),
      occurrences: [
        occurrence([1, 1, 3]),
        occurrence([2, 1, 4], symbol, SymbolRole.Definition),
        occurrence([3, 1, 6], "local 1"),
        occurrence([4, 1, 5]),
        occurrence([5, 1, 12], other),
        occurrence([6, 1, 9]),
        occurrence([6, 1, 9], other),
      ],
    },
    { rel: "a.tsx", text: "<Other />", occurrences: [occurrence([0, 1, 6])] },
  ].map(({ rel, text, occurrences }) => ({
    rel,
    abs: path.join(root, rel),
    text,
    document: create(DocumentSchema, { relativePath: rel, occurrences }),
  }));
  const site = (range: Range, target = symbol): RenderSite => ({ range, symbol: target });
  const output = syntaxLayer(
    documents,
    new Map([
      [
        file,
        [
          site([6, 1, 6, 9], other),
          site([6, 1, 6, 9]),
          site([4, 1, 4, 5]),
          site([5, 1, 5, 12]),
          site([4, 1, 4, 5]),
          site([3, 1, 3, 6], "local 1"),
          site([2, 1, 2, 4]),
          site([1, 1, 1, 8]),
          site([0, 1, 0, 5]),
        ],
      ],
      ["a.tsx", [site([0, 1, 0, 6])]],
    ]),
  );
  assert.deepEqual(output.entry, { status: "ok" });
  assert.deepEqual(
    output.rows.filter((row) => "row" in row && row.row === "renders"),
    [
      { row: "renders", file: "a.tsx", sites: [site([0, 1, 0, 6])] },
      {
        row: "renders",
        file,
        sites: [site([4, 1, 4, 5]), site([6, 1, 6, 9]), site([6, 1, 6, 9], other)],
      },
    ],
  );
});

test("import rows carry only exact indexed name tokens, in source order", (t) => {
  const root = project(t, {
    "package.json": '{"name":"probe","version":"1.0.0","type":"module"}',
    "tsconfig.json": JSON.stringify({
      compilerOptions: { allowJs: true, module: "nodenext" },
      include: ["src"],
    }),
    "src/target.js": "export const a = 1;\n",
    "src/target.cjs": "module.exports = { a: 1 };\n",
    "src/modern.mjs": [
      'import { a as alias } from "./target.js";',
      'export { a as other } from "./target.js";',
      'export * from "./target.js";',
      'import "./target.js";',
      "export { alias };",
      'export const load = () => import("./target.js");',
      'const { a: common } = require("./target.cjs");',
      "",
    ].join("\n"),
    "src/common/package.json": '{"name":"probe-common","version":"1.0.0","type":"commonjs"}',
    "src/common/legacy.js": 'const { a } = require("../target.cjs");\nexports.value = a;\n',
    "src/legacy.cjs": [
      'const { a: copy } = require("./target.cjs");',
      'const { a: missing } = require("./missing.js");',
      "function requireLike() { return { a: 0 }; }",
      'const { a } = requireLike("./target.js");',
      "function shadow(require = requireLike) {",
      '  const { a } = require("./target.js");',
      "  return a;",
      "}",
      "exports.value = copy + missing + a + shadow();",
      "",
    ].join("\n"),
  });
  const indexed = index(t, root, "base,syntax");
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const imports = rows(indexed.out).filter((row) => row.row === "imports");
  for (const row of imports)
    assert.deepEqual(schemaErrors("syntax-fact.schema.json", row), [], JSON.stringify(row));
  assert.deepEqual(imports, [
    { row: "imports", file: "src/common/legacy.js", sites: [[0, 8, 0, 9]] },
    { row: "imports", file: "src/legacy.cjs", sites: [[0, 8, 0, 9]] },
    {
      row: "imports",
      file: "src/modern.mjs",
      sites: [
        [0, 9, 0, 10],
        [0, 14, 0, 19],
        [1, 9, 1, 10],
        [1, 14, 1, 19],
        [6, 8, 6, 9],
      ],
    },
  ]);
});

test("import rows reject unsupported syntax even when the index refers to its names", (t) => {
  const dir = scratch(t);
  const lines = [
    'const { first = () => { const { inner } = require("./m.cjs"); }, last } = require("./m.cjs");',
    'const { "literal": rename } = require("./m.cjs");',
    'const { absent } = require("./m.cjs");',
    'const { optional } = require?.("./m.cjs");',
    'const { member } = loader.require("./m.cjs");',
    'const { multiple } = require("./m.cjs", settings);',
    "const { dynamic } = require(moduleName);",
    'const { ...rest } = require("./m.cjs");',
    'const [tuple] = require("./m.cjs");',
    "const { number } = 1;",
    'const { ["computed"]: local } = require("./m.cjs");',
    'function shadow(require) { const { shadowed } = require("./m.cjs"); }',
    "export { local };",
    'const { plain } = helper("./m.cjs");',
    "for (const { notInit } of items) {}",
    'export { renamed as "multi\\',
    'line" } from "./m.cjs";',
  ];
  const names = [
    [0, "first"],
    [0, "inner"],
    [0, "last"],
    [1, '"literal"'],
    [3, "optional"],
    [4, "member"],
    [5, "multiple"],
    [6, "dynamic"],
    [7, "rest"],
    [8, "tuple"],
    [9, "number"],
    [10, '["computed"]'],
    [11, "shadowed"],
    [12, "local"],
    [13, "plain"],
    [14, "notInit"],
  ] as const;
  const ranges = names.map(([line, name]) => {
    const start = lines[line]!.indexOf(name);
    return [line, start, line, start + name.length];
  });
  const symbol = "scip-typescript npm probe 1.0.0 source/value.";
  const occurrences = [
    ...ranges.slice().reverse(),
    ranges[0]!,
    [2, 8, 2, 8],
    [15, lines[15]!.indexOf('"'), 16, 5],
  ].map((range) => create(OccurrenceSchema, { range, symbol }));
  const indexed = syntaxLayer(
    ["a.ts", "b.mjs"].map((rel) => ({
      rel,
      abs: path.join(dir, rel),
      text: lines.join("\n") + "\n",
      document: create(DocumentSchema, { relativePath: rel, occurrences }),
    })),
  );
  assert.deepEqual(indexed.entry, { status: "ok" });
  assert.deepEqual(indexed.rows, [{ row: "imports", file: "b.mjs", sites: ranges.slice(0, 4) }]);
});

test("numbered object properties report exact source names while preserving the base index", (t) => {
  const root = project(t, {
    "src/a.ts": [
      "export const values = {",
      "  page: 1,",
      "  page2: 2,",
      '  "two words": 3,',
      '  "has`tick": 4,',
      "  \\u0070lain: 5,",
      "  café: 6,",
      '  "": 7,',
      '  "43": 8,',
      "  42: 9,",
      "};",
      "interface Typed { page2: number }",
      "export const typed: Typed = { page2: 1 };",
      "",
    ].join("\n"),
  });
  const base = index(t, root, "base");
  const full = index(t, root, "base,syntax");
  assert.deepEqual(full.result.layers.syntax, { status: "ok" });
  const hash = (out: string) =>
    createHash("sha256")
      .update(fs.readFileSync(path.join(out, "index.scip")))
      .digest("hex");
  assert.equal(hash(full.out), hash(base.out));
  const identities = rows(full.out).filter((row) => row.row === "identity");
  assert.deepEqual(
    identities,
    ["page", "page2", "two words", "has`tick", "plain", "café", "", "43"].map((name, i) => ({
      row: "identity",
      anchor: { file: "src/a.ts", line: i + 1, col: 2 },
      key_stability: "positional",
      name,
    })),
  );
  for (const row of identities) assert.deepEqual(schemaErrors("syntax-fact.schema.json", row), []);
});

test("numbered object properties require an exact file-local definition", () => {
  const file = "src/a.ts";
  const source =
    "const obj = { good: 1, wide: 2, foreign: 3, plain: 4, other: 5, bad: 6, [dynamic]: 7, " +
    "left: 8, right: 9, leading: 10, trailing: 11 };";
  const sf = ts.createSourceFile(file, source, ts.ScriptTarget.Latest, true);
  const module = "scip-typescript npm probe 1.0.0 src/`a.ts`/";
  const occurrence = (written: string, symbol: string, extra = 0) => {
    const col = source.indexOf(written);
    return create(OccurrenceSchema, {
      symbol,
      symbolRoles: SymbolRole.Definition,
      range: [0, col, col + written.length + extra],
    });
  };
  const definitions = [
    occurrence("", module),
    occurrence("good", module + "good12:"),
    occurrence("wide", module + "wide0:", 1),
    occurrence("foreign", module.replace("a.ts", "b.ts") + "foreign0:"),
    occurrence("plain", module + "plain0."),
    occurrence("other", module + "different0:"),
    occurrence("bad", module + "bad:"),
    occurrence("[dynamic]", module + "`[dynamic]0`:"),
    occurrence("left", module + "`left1x:"),
    occurrence("right", module + "xright1`:"),
    occurrence("leading", module + "leadingx1:"),
    occurrence("trailing", module + "trailing1x:"),
  ];
  const index = (occurrences: typeof definitions) =>
    new IndexedDocument(create(DocumentSchema, { relativePath: file, occurrences }));
  assert.deepEqual(identityFacts(file, sf, index(definitions)), [
    {
      row: "identity",
      anchor: { file, line: 0, col: source.indexOf("good") },
      key_stability: "positional",
      name: "good",
    },
    {
      row: "identity",
      anchor: { file, line: 0, col: source.indexOf("[dynamic]") },
      key_stability: "positional",
    },
  ]);
  assert.deepEqual(identityFacts(file, sf, index(definitions.slice(1))), []);
  assert.deepEqual(
    identityFacts(file, sf, index([occurrence("", module, 1), ...definitions.slice(1)])),
    [],
  );
});

test("short-circuit expressions keep the parser tree and put the right operand in an arm", (t) => {
  const root = project(t, {
    "src/a.ts": `export function f(x: number | undefined) {
  a() && b() && c();
  a() || b();
  x ?? b();
  box().value &&= b();
  box().value ||= b();
  box().value ??= 0;
  a() & b();
  box()?.read();
}
function a() { return 1; }
function b() { return 2; }
function c() { return 3; }
function box() { return { value: 1, read: a }; }
`,
    "src/view.jsx": `export function View(show) {
  return show && <span>{label()}</span>;
}
function label() { return "ready"; }
`,
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const outline = rowAt(indexed.out, 0, 16)!.outline as OutlineNode[];
  assert.deepEqual(
    outline.map(({ k, detail }) => [k, detail]),
    [
      ["branch", "&&"],
      ["branch", "||"],
      ["branch", "??"],
      ["branch", "&&="],
      ["branch", "||="],
      ["branch", "??="],
      ["call", undefined],
      ["call", undefined],
      ["call", undefined],
    ],
  );
  const [chain, ...rest] = outline;
  assert.deepEqual(chain, {
    k: "branch",
    detail: "&&",
    range: [1, 2, 1, 19],
    children: [
      {
        k: "branch",
        detail: "&&",
        range: [1, 2, 1, 12],
        children: [
          { k: "call", range: [1, 2, 1, 5], callee: [1, 2, 1, 3] },
          {
            k: "arm",
            range: [1, 9, 1, 12],
            children: [{ k: "call", range: [1, 9, 1, 12], callee: [1, 9, 1, 10] }],
          },
        ],
      },
      {
        k: "arm",
        range: [1, 16, 1, 19],
        children: [{ k: "call", range: [1, 16, 1, 19], callee: [1, 16, 1, 17] }],
      },
    ],
  });
  assert.deepEqual(
    rest
      .slice(0, 5)
      .map((branch) =>
        branch.children!.map(({ k, range, children }) => [
          k,
          range,
          children?.map((node) => node.k),
        ]),
      ),
    [
      [
        ["call", [2, 2, 2, 5], undefined],
        ["arm", [2, 9, 2, 12], ["call"]],
      ],
      [["arm", [3, 7, 3, 10], ["call"]]],
      [
        ["call", [4, 2, 4, 7], undefined],
        ["arm", [4, 18, 4, 21], ["call"]],
      ],
      [
        ["call", [5, 2, 5, 7], undefined],
        ["arm", [5, 18, 5, 21], ["call"]],
      ],
      [
        ["call", [6, 2, 6, 7], undefined],
        ["arm", [6, 18, 6, 19], undefined],
      ],
    ],
  );
  const view = rows(indexed.out).find(({ anchor }) => {
    const { file, line, col } = anchor as { file: string; line: number; col: number };
    return file === "src/view.jsx" && line === 0 && col === 16;
  });
  const [jsxReturn] = view!.outline as OutlineNode[];
  assert.deepEqual(jsxReturn!.children, [
    {
      k: "branch",
      detail: "&&",
      range: [1, 9, 1, 39],
      children: [
        {
          k: "arm",
          range: [1, 17, 1, 39],
          children: [{ k: "call", range: [1, 24, 1, 31], callee: [1, 24, 1, 29] }],
        },
      ],
    },
  ]);
});

test("a file that does not parse is skipped, and the others keep their rows", (t) => {
  const root = project(t, {
    "src/good.ts": "export function good() {}\n",
    "src/broken.ts": "export function broken( {\n",
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, {
    status: "ok",
    skipped: [{ file: "src/broken.ts", code: "parse-failed" }],
  });
  assert.deepEqual(
    [...new Set(rows(indexed.out).map((row) => (row.anchor as { file: string }).file))],
    ["src/good.ts"],
  );
});

test("TypeScript-only syntax in a JavaScript file skips that file", (t) => {
  const root = project(t, {
    "src/typed.js": "export let x: number = 1;\n",
    "src/plain.js": "export let y = 1;\n",
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, {
    status: "ok",
    skipped: [{ file: "src/typed.js", code: "parse-failed" }],
  });
});

test("an outline deeper than the limit is cut there with an opaque node, and the rest is kept", (t) => {
  let body = "g();";
  for (let i = 0; i <= MAX_DEPTH; i++) body = `if (x) { ${body} }`;
  const root = project(t, {
    "src/deep.ts": `export function deep(x: boolean) { g(); ${body} }\nfunction g() {}\n`,
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const outline = rowAt(indexed.out, 0, 16)!.outline as {
    k: string;
    range: number[];
    children?: unknown[];
  }[];
  assert.deepEqual(outline[0], { k: "call", range: [0, 35, 0, 38], callee: [0, 35, 0, 36] });
  // Each `if` is a branch and its arm: the arm at the last level is written as opaque.
  let node = outline[1]!;
  for (let level = 1; level < MAX_DEPTH; level++) {
    assert.equal(node.k, level % 2 === 1 ? "branch" : "arm", `level ${level}`);
    node = node.children![0] as typeof node;
  }
  assert.equal(node.k, "opaque");
  assert.equal(node.children, undefined);
  assert.deepEqual(Object.keys(node).sort(), ["k", "range"]);
});

test("an outline at the limit is kept whole", (t) => {
  let body = "return g();";
  // The call sits at the last level, under its return and 15 branches and their arms.
  for (let i = 0; i < (MAX_DEPTH - 2) / 2; i++) body = `if (x) { ${body} }`;
  const root = project(t, {
    "src/deep.ts": `export function deep(x: boolean) { ${body} }\nfunction g() {}\n`,
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  assert.doesNotMatch(JSON.stringify(rowAt(indexed.out, 0, 16)!.outline), /opaque/);
  assert.match(JSON.stringify(rowAt(indexed.out, 0, 16)!.outline), /"k":"call"/);
});

test("an outline outside the extent the index gives its definition is withheld", (t) => {
  const root = project(t, {
    "src/a.ts": [
      "export function f() {",
      "  g();",
      "}",
      "function g() {}",
      "export function h() { const local = () => 1; }",
      "",
    ].join("\n"),
  });
  const dir = scratch(t);
  const symbol = "scip-typescript npm probe 1.0.0 src/`a.ts`/";
  const parts = [
    create(IndexSchema, {
      metadata: create(MetadataSchema, {
        toolInfo: create(ToolInfoSchema, { name: "scip-typescript", version: INDEXER_VERSION }),
      }),
    }),
    create(IndexSchema, {
      documents: [
        create(DocumentSchema, {
          relativePath: "src/a.ts",
          positionEncoding: PositionEncoding.UTF16CodeUnitOffsetFromLineStart,
          occurrences: [
            create(OccurrenceSchema, {
              symbol,
              range: [0, 0, 0],
              symbolRoles: SymbolRole.Definition,
            }),
            // An extent that ends on the first line, before the call on the second.
            create(OccurrenceSchema, {
              symbol: `${symbol}f().`,
              range: [0, 16, 17],
              enclosingRange: [0, 0, 0, 21],
              symbolRoles: SymbolRole.Definition,
            }),
            create(OccurrenceSchema, { symbol: `${symbol}g().`, range: [1, 2, 3] }),
            create(OccurrenceSchema, {
              symbol: `${symbol}g().`,
              range: [3, 9, 10],
              symbolRoles: SymbolRole.Definition,
            }),
            create(OccurrenceSchema, {
              symbol: `${symbol}h().`,
              range: [4, 16, 17],
              enclosingRange: [4, 36, 4, 43],
              symbolRoles: SymbolRole.Definition,
            }),
          ],
        }),
      ],
    }),
  ];
  const file = path.join(dir, "index.scip");
  fs.writeFileSync(file, Buffer.concat(parts.map((part) => toBinary(IndexSchema, part))));
  const indexed = index(t, root, undefined, stubIndexer(dir, { index: file }));
  assert.deepEqual(indexed.result.layers.syntax, {
    status: "ok",
    skipped: [{ file: "src/a.ts", code: "outline-outside-definition" }],
  });
  const f = rowAt(indexed.out, 0, 16);
  assert.equal(f!.outline, undefined);
  assert.equal(f!.visibility, "export");
  const h = rowAt(indexed.out, 4, 16);
  assert.equal(h!.outline, undefined);
  assert.equal(h!.visibility, "export");
});

test("a failed base fails the syntax layer as base-failed and writes no syntax.jsonl", (t) => {
  const root = path.join(scratch(t), "root");
  writeTree(root, { "src/a.ts": "export const a = 1;\n" });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, {
    status: "failed",
    diagnostics: [{ code: "base-failed" }],
  });
  assert.deepEqual(fs.readdirSync(indexed.out), ["result.json"]);
});

test("with --layers base the syntax layer is neither run nor answered", (t) => {
  const root = project(t, { "src/a.ts": "export const a = 1;\n" });
  const indexed = index(t, root, "base");
  assert.equal(indexed.result.layers.syntax, undefined);
  assert.equal(fs.existsSync(path.join(indexed.out, "syntax.jsonl")), false);
});

test("an anchor resolves only where the index holds one definition site at its start", () => {
  const definition = (symbol: string, range: number[]) =>
    create(OccurrenceSchema, { symbol, range, symbolRoles: SymbolRole.Definition });
  const document = create(DocumentSchema, {
    occurrences: [
      definition("p a/x().", [0, 4, 5]),
      definition("p a/x/", [0, 4, 5]),
      definition("p a/y().", [1, 4, 5]),
      definition("p a/y().", [1, 4, 5]),
      definition("local 1", [2, 4, 5]),
    ],
  });
  const indexed = new IndexedDocument(document);
  assert.equal(indexed.definitionAt(0, 4), undefined, "two symbols at one start");
  assert.equal(
    indexed.definitionAt(1, 4)?.symbol,
    "p a/y().",
    "a repeated observation is one site",
  );
  assert.equal(indexed.definitionAt(2, 4), undefined, "a local is no definition of the base");
});

test("a call in a parameter's default value, a destructuring pattern's, or an arrow's expression body, is in the definition's outline", (t) => {
  const root = project(t, {
    "src/a.ts": [
      "export function g() { return 1; }",
      "export function withDefault(a: number = g()) { return a; }",
      "export const arrowDefault = (a: number = g()) => a;",
      "export const expressionBody = () => g();",
      "export function pattern({ a = g() } = {}, [b = g()] = [], c = g()) { return a + b + c; }",
      "",
    ].join("\n"),
  });
  const indexed = index(t, root);
  const outlines = new Map(
    rows(indexed.out).map((row) => [(row.anchor as { line: number }).line, row.outline]),
  );
  assert.deepEqual(outlines.get(1), [
    { k: "call", range: [1, 40, 1, 43], callee: [1, 40, 1, 41] },
    { k: "exit", detail: "return", range: [1, 47, 1, 56] },
  ]);
  assert.deepEqual(outlines.get(2), [{ k: "call", range: [2, 41, 2, 44], callee: [2, 41, 2, 42] }]);
  assert.deepEqual(outlines.get(3), [{ k: "call", range: [3, 36, 3, 39], callee: [3, 36, 3, 37] }]);
  // Defaults inside a destructuring pattern, in source order, before the pattern's own default.
  assert.deepEqual(outlines.get(4), [
    { k: "call", range: [4, 30, 4, 33], callee: [4, 30, 4, 31] },
    { k: "call", range: [4, 47, 4, 50], callee: [4, 47, 4, 48] },
    { k: "call", range: [4, 62, 4, 65], callee: [4, 62, 4, 63] },
    { k: "exit", detail: "return", range: [4, 69, 4, 86] },
  ]);
});

test("using and await using are a variable's qualifiers as written", (t) => {
  const root = project(t, {
    "src/a.ts": [
      "declare const r: Disposable & AsyncDisposable;",
      "using plain = r;",
      "await using later = r;",
      "export {};",
      "",
    ].join("\n"),
  });
  const indexed = index(t, root);
  const qualifiers = new Map(
    rows(indexed.out).map((row) => [(row.anchor as { line: number }).line, row.qualifiers]),
  );
  assert.deepEqual(qualifiers.get(1), ["using"]);
  assert.deepEqual(qualifiers.get(2), ["await using"]);
});

test("the module's outline is its top-level code, up to the declarations with rows", (t) => {
  const root = project(t, {
    "src/m.ts": [
      "export function f(): number { return 1; }",
      "f();",
      "const a = f(), { b } = { b: f() };",
      "export default [() => f()];",
      "",
    ].join("\n"),
  });
  const indexed = index(t, root);
  assert.deepEqual(rowAt(indexed.out, 0, 0), {
    anchor: { file: "src/m.ts", line: 0, col: 0 },
    body: [0, 0, 4, 0],
    outline: [
      { k: "call", range: [1, 0, 1, 3], callee: [1, 0, 1, 1] },
      { k: "call", range: [2, 28, 2, 31], callee: [2, 28, 2, 29] },
      {
        k: "closure",
        range: [3, 16, 3, 25],
        children: [{ k: "call", range: [3, 22, 3, 25], callee: [3, 22, 3, 23] }],
      },
    ],
  });
  assert.deepEqual(rowAt(indexed.out, 2, 6)!.outline, [
    { k: "call", range: [2, 10, 2, 13], callee: [2, 10, 2, 11] },
  ]);
});

test("a class, an enum and a namespace outline what runs in them outside their members' rows", (t) => {
  const root = project(t, {
    "src/c.ts": [
      "export function f(): number { return 1; }",
      "function mix<T>(base: T): T { return base; }",
      "function deco(_: unknown) { return (_t: unknown, _k: string) => {}; }",
      "class Base { constructor() { f(); } }",
      "export class H extends mix(Base) {",
      "  static { f(); }",
      "  [Symbol.iterator]() { f(); return [][Symbol.iterator](); }",
      "  @deco(f()) m() {}",
      "}",
      "export enum E { A = f(), B }",
      "export namespace N { f(); export const v = f(); }",
      "",
    ].join("\n"),
    "tsconfig.json": JSON.stringify({
      compilerOptions: { experimentalDecorators: true },
      include: ["src"],
    }),
  });
  const indexed = index(t, root);
  const f = (line: number, col: number) => ({
    k: "call",
    range: [line, col, line, col + 3],
    callee: [line, col, line, col + 1],
  });
  assert.deepEqual(rowAt(indexed.out, 3, 6)!.outline, [], "Base's constructor has a row");
  assert.deepEqual(rowAt(indexed.out, 4, 13)!.outline, [
    { k: "call", range: [4, 23, 4, 32], callee: [4, 23, 4, 26] },
    { k: "closure", range: [5, 2, 5, 17], children: [f(5, 11)] },
    {
      k: "closure",
      range: [6, 2, 6, 60],
      children: [
        f(6, 24),
        {
          k: "exit",
          detail: "return",
          range: [6, 29, 6, 58],
          children: [{ k: "call", range: [6, 36, 6, 57] }],
        },
      ],
    },
  ]);
  // The decorator is the method's attribute; its call is in no outline.
  assert.deepEqual(rowAt(indexed.out, 7, 13), {
    anchor: { file: "src/c.ts", line: 7, col: 13 },
    body: [7, 2, 7, 19],
    attributes: ["deco"],
    outline: [],
  });
  assert.deepEqual(rowAt(indexed.out, 9, 12)!.outline, []);
  assert.deepEqual(rowAt(indexed.out, 9, 16)!.outline, [f(9, 20)]);
  assert.equal(rowAt(indexed.out, 9, 25)!.outline, undefined);
  assert.deepEqual(rowAt(indexed.out, 10, 17)!.outline, [f(10, 21)]);
  assert.deepEqual(rowAt(indexed.out, 10, 39)!.outline, [f(10, 43)]);
});

test("new calls a constructor only where the index defines it", (t) => {
  const root = project(t, {
    "src/k.ts": [
      "export function f(): number { return 1; }",
      "class Plain { constructor() { f(); } }",
      "class Modified { public constructor() { f(); } }",
      "class Inherited extends Plain {}",
      "class Empty {}",
      "export const made = [new Plain(), new Modified(), new Inherited(), new Empty()];",
      "export function local() { class L {} return new L(); }",
      "",
    ].join("\n"),
  });
  const indexed = index(t, root);
  // The index refers to the class itself at `Empty`, which declares no constructor.
  assert.deepEqual(rowAt(indexed.out, 5, 13)!.outline, [
    { k: "call", range: [5, 21, 5, 32], callee: [5, 25, 5, 30] },
    { k: "call", range: [5, 34, 5, 48] },
    { k: "call", range: [5, 50, 5, 65] },
    { k: "call", range: [5, 67, 5, 78] },
  ]);
  // A local class is no symbol of the base.
  assert.deepEqual(rowAt(indexed.out, 6, 16)!.outline, [
    {
      k: "exit",
      detail: "return",
      range: [6, 37, 6, 52],
      children: [{ k: "call", range: [6, 44, 6, 51] }],
    },
  ]);
  // The modified constructor has no row; its body is the class's.
  assert.deepEqual(rowAt(indexed.out, 2, 6)!.outline, [
    {
      k: "closure",
      range: [2, 17, 2, 46],
      children: [{ k: "call", range: [2, 40, 2, 43], callee: [2, 40, 2, 41] }],
    },
  ]);
});

test("rows are in the order of their file and position, whatever order the index lists documents in", (t) => {
  const root = project(t, {
    "tsconfig.json": JSON.stringify({ files: ["src/z.ts", "src/a.ts"] }),
    "src/z.ts": "export const z = 1;\n",
    "src/a.ts": "// A comment before the first token.\nexport const a = 1;\n",
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  assert.deepEqual(
    rows(indexed.out).map((row) => row.anchor),
    [
      { file: "src/a.ts", line: 0, col: 0 },
      { file: "src/a.ts", line: 1, col: 13 },
      { file: "src/z.ts", line: 0, col: 0 },
      { file: "src/z.ts", line: 0, col: 13 },
    ],
  );
  // The module is anchored at the file's start, where the index defines it, and its body runs
  // from its first token, as the extent scip-typescript gives it.
  assert.deepEqual(rowAt(indexed.out, 0, 0)!.body, [1, 0, 2, 0]);
});

test("an unnamed class, object members and a string-named constructor get no ordinary row", (t) => {
  const root = project(t, {
    "src/a.ts": [
      "export function f(): number { return 1; }",
      "export default class { m() { f(); } }",
      "export const C = class { n() { f(); } };",
      'class Q { "constructor"(x: number) { f(); } }',
      "export const o = { om() { f(); }, op: () => f() };",
      "",
    ].join("\n"),
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const emitted = rows(indexed.out);
  assert.deepEqual(
    emitted
      .filter((row) => row.row === undefined)
      .map((row) => {
        const anchor = row.anchor as { line: number; col: number };
        return [anchor.line, anchor.col];
      }),
    [
      [0, 0],
      [0, 16],
      [2, 13],
      [3, 6],
      [4, 13],
    ],
  );
  assert.deepEqual(
    emitted.filter((row) => row.row === "identity"),
    [
      {
        row: "identity",
        anchor: { file: "src/a.ts", line: 4, col: 34 },
        key_stability: "positional",
        name: "op",
      },
    ],
  );
  // What they run is in the outline around them.
  const closure = (line: number, from: number, to: number, call: number) => ({
    k: "closure",
    range: [line, from, line, to],
    children: [
      { k: "call", range: [line, call, line, call + 3], callee: [line, call, line, call + 1] },
    ],
  });
  assert.deepEqual(rowAt(indexed.out, 0, 0)!.outline, [closure(1, 23, 35, 29)]);
  assert.deepEqual(rowAt(indexed.out, 2, 13)!.outline, [closure(2, 25, 37, 31)]);
  assert.deepEqual(rowAt(indexed.out, 3, 6)!.outline, [closure(3, 10, 43, 37)]);
  assert.deepEqual(rowAt(indexed.out, 4, 13)!.outline, [
    { ...closure(4, 19, 32, 26), name: [4, 19, 4, 21] },
    { ...closure(4, 38, 47, 44), name: [4, 34, 4, 36] },
  ]);
});

test("local JSX targets follow the opening tag's lexical binding", (t) => {
  const source = [
    "export function View(callback: () => null) {",
    "  const Local = () => null;",
    "  let Changed = () => null;",
    "  [Changed] = [callback];",
    "  { const Local = callback; <Local />; }",
    "  <Changed />;",
    "  <Local>{Local()}</Local>;",
    "  return <Local />;",
    "}",
    "",
  ].join("\n");
  const indexed = index(t, project(t, { "src/view.tsx": source }), "base,syntax");
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const outline = rowAt(indexed.out, 0, 16)!.outline as OutlineNode[];
  const target = [1, 8, 1, 13];
  assert.deepEqual(outline.slice(2), [
    {
      k: "jsx",
      range: [6, 2, 6, 26],
      tag: [6, 3, 6, 8],
      target,
      children: [{ k: "call", range: [6, 10, 6, 17], callee: [6, 10, 6, 15], target }],
    },
    {
      k: "exit",
      detail: "return",
      range: [7, 2, 7, 19],
      children: [{ k: "jsx", range: [7, 9, 7, 18], tag: [7, 10, 7, 15], target }],
    },
  ]);
});

test("local JSX targets keep calls at the outline depth limit", (t) => {
  const source = [
    "export function View(condition: boolean) {",
    "  const Local = () => null;",
    ...Array.from({ length: MAX_DEPTH / 2 - 1 }, () => "if (condition) {"),
    "  return <Local>{Local()}</Local>;",
    ...Array.from({ length: MAX_DEPTH / 2 - 1 }, () => "}"),
    "}",
    "",
  ].join("\n");
  const indexed = index(t, project(t, { "src/view.tsx": source }), "base,syntax");
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  let [closure, branch] = rowAt(indexed.out, 0, 16)!.outline as OutlineNode[];
  assert.equal(closure!.k, "closure");
  for (let i = 0; i < MAX_DEPTH / 2 - 1; i++) {
    assert.equal(branch!.k, "branch");
    [branch] = branch!.children![0]!.children!;
  }
  assert.equal(branch!.k, "exit");
  const line = MAX_DEPTH / 2 + 1;
  assert.deepEqual(branch!.children, [
    { k: "call", range: [line, 17, line, 24], callee: [line, 17, line, 22], target: closure!.name },
  ]);
});

test("local call targets follow lexical bindings and exclude writes and indirect calls", (t) => {
  const source = [
    "export function outer(callback: () => void) {",
    "  const stable = () => {};",
    "  stable();",
    "  let changed = () => {};",
    "  changed();",
    "  [changed] = [() => {}];",
    "  changed();",
    "  function named() { named(); }",
    "  named();",
    "  function overwritten() {}",
    "  overwritten = () => {};",
    "  overwritten();",
    "  { const stable = callback; stable(); }",
    "  const alias = stable;",
    "  alias();",
    "  const object = { method() {} };",
    "  object.method();",
    "  callback();",
    String.raw`  st\u0061ble();`,
    "  function many(x: number): void;",
    "  function many(x: string): void;",
    "  function many(x: number | string) {}",
    "  many(0);",
    "}",
    "",
  ].join("\n");
  const indexed = index(t, project(t, { "src/a.ts": source }), "base,syntax");
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const outline = rowAt(indexed.out, 0, 16)!.outline as OutlineNode[];
  const calls: { callee?: number[]; target?: number[] }[] = [];
  const stack = [...outline];
  while (stack.length > 0) {
    const node = stack.shift()!;
    if (node.k === "call") calls.push(node);
    stack.unshift(...(node.children ?? []));
  }
  assert.deepEqual(
    calls.filter((node) => node.target).map((node) => [node.callee, node.target]),
    [
      [
        [2, 2, 2, 8],
        [1, 8, 1, 14],
      ],
      [
        [7, 21, 7, 26],
        [7, 11, 7, 16],
      ],
      [
        [8, 2, 8, 7],
        [7, 11, 7, 16],
      ],
    ],
  );
  assert.equal(calls.length, 12);
});

test("local call targets stay within the emitted outline and exclude dynamic lookup", (t) => {
  const root = project(t, {
    "src/cut.ts": [
      "export function outer(condition: boolean) {",
      ...Array.from({ length: MAX_DEPTH }, () => "if (condition) {"),
      "var hidden = () => {};",
      ...Array.from({ length: MAX_DEPTH }, () => "}"),
      "hidden();",
      "}",
      "",
    ].join("\n"),
    "src/eval.ts": 'export function outer() { let f = () => {}; (eval)("f = g"); f(); }\n',
    "src/with.js": "function outer(object) { const f = () => {}; with (object) {} f(); }\n",
    "src/plain.cjs": "function outer() { const f = () => {}; f(); }\n",
    "src/plain.js": "function outer() { const f = () => {}; f(); }\n",
    "src/tag.ts":
      "export function outer() { const tag = () => {}; tag`hi`; }\nexport interface Empty {}\n",
  });
  const indexed = index(t, root, "base,syntax");
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const byFile = new Map(
    rows(indexed.out)
      .filter((row) => (row.anchor as { line: number }).line === 0)
      .map((row) => [(row.anchor as { file: string }).file, JSON.stringify(row.outline)]),
  );
  for (const file of ["src/cut.ts", "src/eval.ts", "src/with.js"]) {
    const outline = byFile.get(file)!;
    assert.match(outline, /"k":"call"/, file);
    assert.doesNotMatch(outline, /"target"/, file);
  }
  assert.match(byFile.get("src/tag.ts")!, /"target":\[/);
  assert.match(byFile.get("src/plain.cjs")!, /"target":\[/);
  assert.match(byFile.get("src/plain.js")!, /"target":\[/);
});

test("local call targets preserve global SCIP references and script bindings stay unresolved", (t) => {
  const root = scratch(t);
  const closure = "const helper = () => {};\nhelper();\n";
  const output = syntaxLayer(
    [
      { rel: "global.js", text: closure },
      { rel: "module.mjs", text: "export {};\n" + closure },
      { rel: "indexed.mjs", text: "export {};\n" + closure, indexed: true },
    ].map(({ rel, text, indexed }) => {
      const symbol = "scip-typescript npm probe 1.0.0 `" + rel + "`/";
      return {
        rel,
        abs: path.join(root, rel),
        text,
        document: create(DocumentSchema, {
          relativePath: rel,
          occurrences: [
            create(OccurrenceSchema, {
              symbol,
              range: [0, 0, 0],
              symbolRoles: SymbolRole.Definition,
            }),
            ...(indexed
              ? [create(OccurrenceSchema, { symbol: symbol + "helper().", range: [2, 0, 6] })]
              : []),
          ],
        }),
      };
    }),
  );
  assert.deepEqual(output.entry, { status: "ok" });
  assert.deepEqual(
    output.rows.flatMap((row) => {
      if ("row" in row) return [];
      return (row.outline ?? [])
        .filter((node) => node.target !== undefined)
        .map((node) => [row.anchor.file, node.callee, node.target]);
    }),
    [["module.mjs", [2, 0, 2, 6], [1, 6, 1, 12]]],
  );
});

test("only direct closure declarations contribute a name range", (t) => {
  const root = project(t, {
    "src/a.ts": [
      "export function outer() {",
      "  /*🦀*/ const arrow = () => 0;",
      "  const expr = function inside() {};",
      "  function declared() {}",
      '  const object = { method() {}, "prop": () => 0, ["computed"]: () => 0 };',
      "  const { missing = () => 0 } = {};",
      "  let assigned; assigned = () => 0;",
      "  function signature(): number;",
      "  function signature() { return 0; }",
      "  return () => 0;",
      "}",
    ].join("\n"),
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const row = rowAt(indexed.out, 0, 16)!;
  assert.deepEqual(schemaErrors("syntax-fact.schema.json", row), []);
  const outline = row.outline as { k: string; name?: number[]; children?: unknown[] }[];
  assert.deepEqual(
    outline.filter((node) => node.k === "closure").map((node) => node.name),
    [
      [1, 15, 1, 20],
      [2, 8, 2, 12],
      [3, 11, 3, 19],
      [4, 19, 4, 25],
      [4, 32, 4, 38],
      undefined,
      undefined,
      undefined,
      undefined,
      [8, 11, 8, 20],
    ],
  );
  assert.deepEqual(outline.at(-1)?.children, [{ k: "closure", range: [9, 9, 9, 16] }]);
});

for (const [extension, tail] of [
  ["js", "  return f();"],
  ["jsx", "  return <div>{f()}</div>;"],
]) {
  test(`local closure names are present in .${extension} outlines`, (t) => {
    const root = project(t, {
      [`src/a.${extension}`]: [
        "export function outer() {",
        "  const f = () => 1;",
        "  function local() {}",
        tail,
        "}",
      ].join("\n"),
    });
    const indexed = index(t, root);
    assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
    assert.deepEqual((rowAt(indexed.out, 0, 16)!.outline as unknown[]).slice(0, 2), [
      { k: "closure", range: [1, 12, 1, 19], name: [1, 8, 1, 9] },
      { k: "closure", range: [2, 2, 2, 21], name: [2, 11, 2, 16] },
    ]);
  });
}

test("each declarator of a statement has its own body, and the facts written are as written", (t) => {
  const root = project(t, {
    "src/a.ts": [
      "export function f(): number { return 1; }",
      "export const a = 1, b = f();",
      "export const enum K { A = 1 }",
      "function d(..._: unknown[]) { return (..._x: unknown[]) => {}; }",
      "export class W { @(d)() x() {} @d.call y() {} }",
      "",
    ].join("\n"),
    "tsconfig.json": JSON.stringify({
      compilerOptions: { experimentalDecorators: true },
      include: ["src"],
    }),
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  assert.deepEqual(rowAt(indexed.out, 1, 13), {
    anchor: { file: "src/a.ts", line: 1, col: 13 },
    body: [1, 13, 1, 18],
    visibility: "export",
    qualifiers: ["const"],
    outline: [],
  });
  assert.deepEqual(rowAt(indexed.out, 1, 20)!.body, [1, 20, 1, 27]);
  assert.deepEqual(rowAt(indexed.out, 2, 18), {
    anchor: { file: "src/a.ts", line: 2, col: 18 },
    body: [2, 0, 2, 29],
    visibility: "export",
    qualifiers: ["const"],
    outline: [],
  });
  // A decorator that is not a name or a property path of names gives no attribute.
  assert.equal(rowAt(indexed.out, 4, 24)!.attributes, undefined);
  assert.deepEqual(rowAt(indexed.out, 4, 39)!.attributes, ["d.call"]);
});

test("a try without catch or without finally has the arms it has, and a named function called where it is written has no callee", (t) => {
  const root = project(t, {
    "src/a.ts": [
      "export function f(): number { return 1; }",
      "export function t() { try { f(); } finally { f(); } try { f(); } catch { f(); } }",
      "export const v = function g() { return 1; }();",
      "",
    ].join("\n"),
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const call = (col: number) => ({
    k: "call",
    range: [1, col, 1, col + 3],
    callee: [1, col, 1, col + 1],
  });
  assert.deepEqual(rowAt(indexed.out, 1, 16)!.outline, [
    {
      k: "branch",
      detail: "try",
      range: [1, 22, 1, 51],
      children: [
        { k: "arm", detail: "try", range: [1, 26, 1, 34], children: [call(28)] },
        { k: "arm", detail: "finally", range: [1, 43, 1, 51], children: [call(45)] },
      ],
    },
    {
      k: "branch",
      detail: "try",
      range: [1, 52, 1, 79],
      children: [
        { k: "arm", detail: "try", range: [1, 56, 1, 64], children: [call(58)] },
        { k: "arm", detail: "catch", range: [1, 65, 1, 79], children: [call(73)] },
      ],
    },
  ]);
  const [iife] = rowAt(indexed.out, 2, 13)!.outline as Record<string, unknown>[];
  assert.equal(iife!.k, "call");
  assert.deepEqual(iife!.range, [2, 17, 2, 45]);
  assert.equal(iife!.callee, undefined);
});

test("directive prologues preserve literal spelling and belong to their own file or function", (t) => {
  const source = [
    "/* banner */ 'use client';",
    String.raw`"keep \x65scapes";`,
    "'use client';",
    "'';",
    "export async function action() {",
    "  'use server';",
    "  'another';",
    "  return 1;",
    "  'after return';",
    "}",
    "export const arrow = async () => { 'use server'; };",
    "export const withNested = () => { return (() => { 'nested directive'; })(); };",
    "export function stopped() { ; 'use server'; }",
    "export function parenthesized() { ('use server'); 'second'; }",
    "export function templated() { `use server`; 'second'; }",
    "export function block() { { 'ordinary block'; } }",
    "'after the declarations';",
  ];
  const indexed = index(
    t,
    project(t, { "src/directives.ts": source.join("\n") + "\n" }),
    "base,syntax",
  );
  assert.equal(indexed.result.layers.syntax?.status, "ok", indexed.stderr);
  const facts = (line: number, name: string) => {
    const row = rowAt(indexed.out, line, source[line]!.indexOf(name));
    assert.ok(row, name);
    return row;
  };
  assert.deepEqual(rowAt(indexed.out, 0, 0)?.directives, [
    "use client",
    String.raw`keep \x65scapes`,
    "use client",
    "",
  ]);
  assert.deepEqual(facts(4, "action").directives, ["use server", "another"]);
  assert.deepEqual(facts(10, "arrow").directives, ["use server"]);
  const enclosing = facts(11, "withNested");
  assert.ok(!Object.hasOwn(enclosing, "directives"));
  assert.match(
    JSON.stringify(enclosing.outline),
    /"k":"closure"[^}]*"directives":\["nested directive"\]/,
  );
  for (const [line, name] of [
    [12, "stopped"],
    [13, "parenthesized"],
    [14, "templated"],
    [15, "block"],
  ] as const) {
    assert.ok(!Object.hasOwn(facts(line, name), "directives"), name);
  }
  for (const row of rows(indexed.out)) {
    assert.deepEqual(schemaErrors("syntax-fact.schema.json", row), []);
  }
});
