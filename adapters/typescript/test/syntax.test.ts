// The syntax layer's edges: files it skips, outlines it withholds, and how it follows the base.

import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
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
import { MAX_DEPTH } from "../src/syntax/layer.ts";
import { IndexedDocument } from "../src/syntax/positions.ts";
import {
  index,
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
    rows(indexed.out).map((row) => (row.anchor as { file: string }).file),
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

test("an outline deeper than the limit is withheld, and the row keeps its other facts", (t) => {
  let body = "g();";
  for (let i = 0; i <= MAX_DEPTH; i++) body = `if (x) { ${body} }`;
  const root = project(t, {
    "src/deep.ts": `export function deep(x: boolean) { ${body} }\nfunction g() {}\nexport function shallow() { g(); }\n`,
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, {
    status: "ok",
    skipped: [{ file: "src/deep.ts", code: "outline-too-deep" }],
  });
  const [deep, , shallow] = rows(indexed.out);
  assert.deepEqual(deep, {
    anchor: { file: "src/deep.ts", line: 0, col: 16 },
    body: deep!.body,
    visibility: "export",
  });
  assert.ok(Array.isArray(shallow!.outline), "the other row lost its outline");
});

test("an outline outside the extent the index gives its definition is withheld", (t) => {
  const root = project(t, { "src/a.ts": "export function f() {\n  g();\n}\nfunction g() {}\n" });
  const dir = scratch(t);
  const symbol = "scip-typescript npm probe 1.0.0 src/`a.ts`/";
  const parts = [
    create(IndexSchema, {
      metadata: create(MetadataSchema, {
        toolInfo: create(ToolInfoSchema, { name: "scip-typescript", version: "0.6.2" }),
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
  const [f] = rows(indexed.out);
  assert.equal(f!.outline, undefined);
  assert.equal(f!.visibility, "export");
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

test("a call in a parameter's default value, or an arrow's expression body, is in the definition's outline", (t) => {
  const root = project(t, {
    "src/a.ts": [
      "export function g() { return 1; }",
      "export function withDefault(a: number = g()) { return a; }",
      "export const arrowDefault = (a: number = g()) => a;",
      "export const expressionBody = () => g();",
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
