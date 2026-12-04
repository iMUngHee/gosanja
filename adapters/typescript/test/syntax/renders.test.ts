import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
import { pathToFileURL } from "node:url";
import { type Range } from "../../src/syntax/positions.ts";
import type { RenderSite } from "../../src/syntax/renders.ts";
import { index, PINNED_INDEXER, schemaErrors, scratch } from "../support/world.ts";
import { project, rows } from "./support.ts";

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
