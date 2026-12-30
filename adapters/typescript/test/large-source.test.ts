import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
import { SymbolRole } from "@scip-code/scip";
import { readStream } from "../src/scip.ts";
import { index, readJsonl, scratch, writeTree } from "./support/world.ts";

// Generated sources below the indexer's limit of 1,000,000 bytes, each with more items than a
// JavaScript call takes arguments. An indexer that read the whole table again for each member
// would run for hours.
const ITEMS = 130_000;
const LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

// Short names, so that a file of them stays below the limit. None is a reserved word.
const names = Array.from({ length: ITEMS }, (_, ordinal) => {
  const letter = (place: number) => LETTERS[Math.floor(ordinal / 52 ** place) % 52];
  return `${letter(2)}${letter(1)}${letter(0)}_`;
});

test("generated sources near the size limit keep every reference, call and member", (t) => {
  const root = path.join(scratch(t), "root");
  writeTree(root, {
    "package.json": '{"name":"probe","version":"1.0.0"}',
    "tsconfig.json": '{"include":["src"]}',
    "src/calls.ts": `declare function g(): boolean;
export function f() { if (g()) [${"g(),".repeat(ITEMS)}]; }
`,
    "src/statements.ts": `declare function g(): boolean;
export function f() { ${"g();".repeat(ITEMS)} }
`,
    "src/declarations.ts": `export let ${names.join()};
`,
    "src/references.ts": `export const a = 1;
export const b = [${"a,".repeat(ITEMS)}];
`,
    "src/table.ts": `export const table = {${names.map((name) => `${name}:0`).join()}};
`,
  });

  const run = index(t, root);
  assert.equal(run.status, 0, run.stderr);
  for (const layer of ["base", "syntax", "build"]) {
    assert.deepEqual(run.result.layers[layer], { status: "ok" }, layer);
  }

  const occurrences = new Map(
    readStream(fs.readFileSync(path.join(run.out, "index.scip"))).fields.flatMap(({ document }) =>
      document === undefined ? [] : [[document.relativePath, document.occurrences] as const],
    ),
  );
  const count = (file: string, symbol: RegExp, role: number) =>
    occurrences
      .get(file)!
      .filter(
        (found) =>
          symbol.test(found.symbol) && (found.symbolRoles & SymbolRole.Definition) === role,
      ).length;
  assert.equal(count("src/references.ts", /\/a\.$/, 0), ITEMS);
  assert.equal(count("src/table.ts", /\/[A-Za-z]{3}_0:$/, SymbolRole.Definition), ITEMS);

  const rows = readJsonl(path.join(run.out, "syntax.jsonl"));
  const calls = JSON.stringify(rows.map(({ outline }) => outline)).split('"k":"call"').length - 1;
  assert.equal(calls, 2 * ITEMS + 1);
  const declared = rows.filter(
    ({ anchor, row }) => row === undefined && (anchor as { file: string }).file.endsWith("ns.ts"),
  );
  assert.equal(declared.length, ITEMS + 1);
  assert.equal(rows.filter(({ row }) => row === "identity").length, ITEMS);
});
