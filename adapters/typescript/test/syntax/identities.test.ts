import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
import { index, schemaErrors } from "../support/world.ts";
import { project, rows } from "./support.ts";

test("a name that is not well-formed text is left to the index", (t) => {
  const table = String.raw`{ "\ud800": 1, "\ud83d\ude00": 2 }`;
  const root = project(t, { "src/a.ts": `export const a = ${table};\n`, "src/d.json": table });
  fs.writeFileSync(
    path.join(root, "tsconfig.json"),
    '{"compilerOptions":{"module":"nodenext","resolveJsonModule":true},"include":["src","src/*.json"]}',
  );
  const { out, result } = index(t, root);
  assert.deepEqual(result.layers.syntax, { status: "ok" });
  assert.deepEqual(
    rows(out)
      .filter((row) => row.row === "identity")
      .map(({ name }) => name),
    [undefined, "\u{1f600}", undefined, "\u{1f600}"],
  );
  assert.doesNotMatch(fs.readFileSync(path.join(out, "syntax.jsonl"), "utf8"), /\\ud[89ab]/i);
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
