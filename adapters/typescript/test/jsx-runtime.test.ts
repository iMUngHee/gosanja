import assert from "node:assert/strict";
import * as path from "node:path";
import { test, type TestContext } from "node:test";
import { installed, readJsonl, runEngine, scratch, writeTree } from "./support/world.ts";

function runtimeSites(
  t: TestContext,
  jsx: string,
  source: string,
  files: Record<string, string> = {},
) {
  const dir = scratch(t);
  const root = path.join(dir, "project");
  writeTree(root, {
    "package.json": '{"name":"example","version":"1.0.0"}',
    "tsconfig.json": JSON.stringify({
      compilerOptions: { jsx, jsxImportSource: "./runtime", target: "es2022", types: [] },
      include: ["src"],
    }),
    "src/runtime/jsx-runtime.ts": 'export { one as jsx, many as jsxs } from "./factory";\n',
    "src/runtime/jsx-dev-runtime.ts": 'export { dev as jsxDEV } from "./factory";\n',
    "src/runtime/factory.ts": `export function one(...args:unknown[]) {return args}
export function many(...args:unknown[]) {return args}
export function dev(...args:unknown[]) {return args}
`,
    "src/use.tsx": source,
    ...files,
  });
  const out = path.join(dir, "snapshot");
  const adapters = installed(t);
  const indexed = runEngine(t, ["index", "--root", root, "--out", out], adapters);
  assert.equal(indexed.status, 0, indexed.stderr);
  const validated = runEngine(t, ["validate", out, "--root", root], adapters);
  assert.equal(validated.status, 0, validated.stderr);
  return readJsonl(path.join(out, "relations.jsonl"))
    .filter(({ rel, from }) => rel === "ref" && String(from).endsWith("/view()."))
    .flatMap(({ to, sites, roles }) =>
      (sites as [string, number, number, number, number][]).map(([, l, c, el, ec]) => [
        l,
        c,
        el,
        ec,
        String(to).split("/").at(-1),
        roles,
      ]),
    )
    .sort();
}

const view = `export function Card(){return null}
export function view(){
  return <>
    <Card/>
    <p>{/* comment */}hello</p>
  </>
}
`;

test("automatic JSX references the exported runtime at each opening bracket and still renders the component", (t) => {
  assert.deepEqual(runtimeSites(t, "react-jsx", view), [
    [2, 9, 2, 10, "many().", ["read"]],
    [3, 4, 3, 5, "one().", ["read"]],
    [3, 5, 3, 9, "Card().", ["render"]],
    [4, 4, 4, 5, "one().", ["read"]],
  ]);
});

test("development uses jsxDEV for a fragment and for individual elements", (t) => {
  assert.deepEqual(
    runtimeSites(t, "react-jsxdev", view)
      .filter((site) => site[4] !== "Card().")
      .map((site) => site[4]),
    ["dev().", "dev().", "dev()."],
  );
});

test("a per-file import source selects the runtime and a key after a spread falls back to createElement", (t) => {
  const source = `/** @jsxImportSource ./alt */
export function view(props: object) {
  return <box {...props} key="a"><leaf/></box>;
}
`;
  assert.deepEqual(
    runtimeSites(t, "react-jsx", source, {
      "src/alt/jsx-runtime.ts": "export function other() {}\nexport { other as jsx };\n",
    }),
    [[2, 33, 2, 34, "other().", ["read"]]],
  );
});

test("classic, preserve and an unresolved runtime keep just the component reference", (t) => {
  for (const [mode, pragma] of [
    ["react-jsx", "/** @jsxRuntime classic */"],
    ["preserve", ""],
    ["react-jsx", "/** @jsxImportSource missing */"],
  ] as const) {
    assert.deepEqual(runtimeSites(t, mode, pragma + "\n" + view), [
      [4, 5, 4, 9, "Card().", ["render"]],
    ]);
  }
});

test("a resolved external runtime gets an external reference", (t) => {
  const sites = runtimeSites(
    t,
    "react-jsx",
    `/** @jsxImportSource widgets */
export function view(){return <main/>}
`,
    {
      "node_modules/widgets/package.json": '{"name":"widgets","version":"1.0.0"}',
      "node_modules/widgets/jsx-runtime.d.ts":
        "export declare function jsx(...args: unknown[]): unknown;\n",
    },
  );
  assert.deepEqual(sites, [[1, 30, 1, 31, "jsx().", ["read"]]]);
});

test("a shorthand fragment reads the runtime Fragment value as well as the factory", (t) => {
  const sites = runtimeSites(t, "react-jsx", "export function view(){return <></>}\n", {
    "src/runtime/jsx-runtime.ts":
      'export { one as jsx } from "./factory";\nexport const Fragment = Symbol();\n',
  });
  assert.deepEqual(sites, [
    [0, 30, 0, 31, "one().", ["read"]],
    [0, 31, 0, 32, "Fragment.", ["read"]],
  ]);
});
