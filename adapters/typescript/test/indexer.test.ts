import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test, type TestContext } from "node:test";
import { SymbolRole } from "@scip-code/scip";
import { readStream } from "../src/scip.ts";
import { index, scratch, writeTree } from "./support/world.ts";

function project(t: TestContext, sources: Record<string, string>): string {
  const root = path.join(scratch(t), "root");
  writeTree(root, {
    "package.json": '{"name":"probe","version":"1.0.0"}',
    "tsconfig.json": '{"compilerOptions":{"allowJs":true,"jsx":"preserve"},"include":["src"]}',
    ...sources,
  });
  return root;
}

function occurrences(out: string, file: string) {
  const doc = readStream(fs.readFileSync(path.join(out, "index.scip"))).fields.find(
    ({ document }) => document?.relativePath === file,
  )?.document;
  assert.ok(doc, file);
  return doc.occurrences;
}

test("inserting a lexical local leaves the type literal member symbol unchanged", (t) => {
  const type = "export type Result = { readonly item: number };\n";
  const file = "src/result.ts";
  for (const local of ["", "export function read() { const x = 1; return x; }\n"]) {
    const run = index(t, project(t, { [file]: local + type }), "base");
    assert.equal(run.result.layers.base?.status, "ok", run.stderr);
    const member = occurrences(run.out, file).filter(
      ({ symbol, symbolRoles }) =>
        symbol.includes("typeLiteral") && (symbolRoles & SymbolRole.Definition) !== 0,
    );
    assert.deepEqual(
      member.map(({ symbol }) => symbol),
      ["scip-typescript npm probe 1.0.0 src/`result.ts`/Result#typeLiteral0:item."],
    );
  }
});
