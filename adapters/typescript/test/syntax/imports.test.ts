import assert from "node:assert/strict";
import { test } from "node:test";
import { index, schemaErrors } from "../support/world.ts";
import { project, rows } from "./support.ts";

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
