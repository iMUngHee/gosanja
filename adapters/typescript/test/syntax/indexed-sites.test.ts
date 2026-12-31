import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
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
import { INDEXER_VERSION } from "../../src/indexer.ts";
import { identityFacts } from "../../src/syntax/identities.ts";
import { syntaxLayer } from "../../src/syntax/layer.ts";
import type { Range } from "../../src/ranges.ts";
import { IndexedDocument } from "../../src/syntax/positions.ts";
import type { RenderSite } from "../../src/syntax/renders.ts";
import { index, scratch, stubIndexer } from "../support/world.ts";
import { project, rowAt } from "./support.ts";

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
