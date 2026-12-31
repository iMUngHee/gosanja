import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { SymbolRole } from "@scip-code/scip";
import { readStream } from "../src/scip.ts";
import { index, type Indexed, readJsonl, scratch, treeHash, writeTree } from "./support/world.ts";

function check(
  indexed: Indexed,
  files: string[],
  targets: string[],
  unobserved: string[] = [],
): ReturnType<typeof readStream> {
  assert.equal(indexed.status, 0, indexed.stderr);
  assert.deepEqual(indexed.result.layers.base, {
    status: "ok",
    ...(unobserved.length && {
      skipped: unobserved.map((file) => ({ file, code: "unobserved-source" })),
    }),
  });
  assert.deepEqual(indexed.result.layers.build, { status: "ok" });
  const stream = readStream(fs.readFileSync(path.join(indexed.out, "index.scip")));
  assert.deepEqual(
    stream.fields.flatMap((field) => (field.document ? [field.document.relativePath] : [])),
    files,
  );
  const rows = readJsonl(path.join(indexed.out, "build.jsonl"));
  assert.deepEqual(
    rows.filter((row) => row.row === "target").map((row) => row.name),
    targets,
  );
  assert.deepEqual(fs.readdirSync(indexed.out).sort(), [
    "build.jsonl",
    "index.scip",
    "result.json",
  ]);
  return stream;
}

test("a read-only jsconfig uses compiler include, exclude and alias resolution", (t) => {
  const root = scratch(t);
  writeTree(root, {
    "jsconfig.json": `{
      "compilerOptions": {"baseUrl":"./src","paths":{"@source/*":["./*"]}},
      "include":["src"], "exclude":["src/ignored.js"]
    }`,
    "src/used.js": "export const value = 1;\n",
    "src/main.js": 'import { value } from "@source/used";\nexport const answer = value;\n',
    "src/ignored.js": "export const ignored = false;\n",
    "outside.js": "export const unrelated = false;\n",
  });
  const before = treeHash(root);
  const paths = [
    root,
    path.join(root, "src"),
    ...[...before.keys()].map((key) => path.join(root, key)),
  ];
  const modes = new Map(paths.map((file) => [file, fs.statSync(file).mode & 0o777]));
  for (const [file, mode] of modes) fs.chmodSync(file, mode & ~0o222);
  try {
    const stream = check(
      index(t, root, "base,build"),
      ["src/used.js", "src/main.js"],
      ["jsconfig.json"],
      ["outside.js", "src/ignored.js"],
    );
    assert.equal(fileURLToPath(stream.metadata[0]!.projectRoot), root);
    const docs = stream.fields.flatMap((field) => (field.document ? [field.document] : []));
    const definition = docs[0]!.occurrences.find(
      (o) => (o.symbolRoles & SymbolRole.Definition) !== 0 && o.symbol.endsWith("/value."),
    );
    assert.ok(definition);
    assert.ok(
      docs[1]!.occurrences.some((o) => o.symbol === definition.symbol && o.symbolRoles === 0),
    );
    assert.deepEqual(treeHash(root), before);
  } finally {
    for (const [file, mode] of modes) fs.chmodSync(file, mode);
  }
});

for (const scope of ["jsconfig root", "mixed workspace"]) {
  test(`a ${scope} observes JSX values and skips type-only tags`, (t) => {
    const root = scratch(t);
    const projects =
      scope === "jsconfig root"
        ? [{ dir: "", name: "site", config: "jsconfig.json" }]
        : [
            { dir: "packages/app/", name: "app", config: "jsconfig.json" },
            { dir: "packages/lib/", name: "lib", config: "tsconfig.json" },
          ];
    if (scope === "mixed workspace") {
      writeTree(root, { "pnpm-workspace.yaml": "packages: [packages/*]\n" });
    }
    const view = "export const View = () => <><Twin/><InterfaceOnly/><TypeAlias/></>;";
    for (const { dir, name, config } of projects) {
      writeTree(root, {
        [`${dir}package.json`]: JSON.stringify({ name, version: "1.0.0" }),
        [`${dir}${config}`]:
          '{"compilerOptions":{"jsx":"preserve","module":"esnext","moduleResolution":"bundler"},"include":["src"]}',
        [`${dir}src/components.ts`]: [
          "export interface Twin { value: string }",
          "export function Twin() { return null; }",
          "export interface InterfaceOnly { value: string }",
        ].join("\n"),
        [`${dir}src/view.tsx`]: [
          'import { Twin, InterfaceOnly } from "./components.js";',
          'import type { Twin as TypeAlias } from "./components.js";',
          view,
        ].join("\n"),
      });
    }
    const indexed = index(t, root, "base,syntax");
    assert.equal(indexed.status, 0, indexed.stderr);
    assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
    const column = view.indexOf("<Twin") + 1;
    assert.deepEqual(
      readJsonl(path.join(indexed.out, "syntax.jsonl")).filter((row) => row.row === "renders"),
      projects.map(({ dir, name }) => ({
        row: "renders",
        file: `${dir}src/view.tsx`,
        sites: [
          {
            range: [2, column, 2, column + "Twin".length],
            symbol: `scip-typescript npm ${name} 1.0.0 src/\`components.ts\`/Twin().`,
          },
        ],
      })),
    );
  });
}

test("jsconfig implies allowJs when compilerOptions is absent and respects explicit false", (t) => {
  const root = scratch(t);
  const files = {
    "src/item.ts": "export const typed = 1;\n",
    "src/another.js": "export const javascript = 2;\n",
  };
  writeTree(root, { ...files, "jsconfig.json": '{"include":["src"]}' });
  check(index(t, root, "base,build"), ["src/another.js", "src/item.ts"], ["jsconfig.json"]);
  writeTree(root, { "jsconfig.json": '{"compilerOptions":{"allowJs":false},"include":["src"]}' });
  check(index(t, root, "base,build"), ["src/item.ts"], ["jsconfig.json"]);
});

test("pnpm expands member directories in byte order and skips excluded or unconfigured packages", (t) => {
  const root = scratch(t);
  writeTree(root, {
    "pnpm-workspace.yaml": "packages: [./packages/*, packages/z, '!packages/nope', absent/*]\n",
    "package.json": '{"workspaces":123}',
    "packages/z/package.json": '{"name":"z"}',
    "packages/z/jsconfig.json": '{"files":["z.js"]}',
    "packages/z/z.js": "export const z = 1;\n",
    "packages/a/package.json": '{"name":"a"}',
    "packages/a/tsconfig.json": '{"files":["a.ts"]}',
    "packages/a/jsconfig.json": '{"compilerOptions":{"invalid":true}}',
    "packages/a/a.ts": "export const a = 1;\n",
    "packages/nope/package.json": '{"name":"nope"}',
    "packages/nope/tsconfig.json": '{"compilerOptions":{"invalid":true}}',
    "packages/no-config/package.json": '{"name":"no-config"}',
    "packages/no-package/tsconfig.json": '{"compilerOptions":{"invalid":true}}',
  });
  check(
    index(t, root, "base,build"),
    ["packages/a/a.ts", "packages/z/z.js"],
    ["packages/a/tsconfig.json", "packages/z/jsconfig.json"],
  );
});

test("pnpm uses only the root when packages is omitted, and a recursive glob skips dependencies", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "root");
  writeTree(root, {
    "pnpm-workspace.yaml": "",
    "package.json": '{"workspaces":["nested/*"]}',
    "nested/pkg/package.json": '{"name":"pkg"}',
    "nested/pkg/tsconfig.json": '{"files":["a.ts"]}',
    "nested/pkg/a.ts": "export const a = 1;\n",
    "not-a-package/package.json/entry": "",
    "not-a-package/tsconfig.json": '{"compilerOptions":{"invalid":true}}',
    "node_modules/pkg/package.json": "{}",
    "node_modules/pkg/tsconfig.json": '{"compilerOptions":{"invalid":true}}',
  });
  writeTree(dir, {
    "outside/package.json": "{}",
    "outside/tsconfig.json": '{"compilerOptions":{"invalid":true}}',
  });
  fs.symlinkSync(path.join(dir, "outside"), path.join(root, "linked"));
  for (const manifest of ["", "sharedWorkspaceLockfile: false\n"]) {
    writeTree(root, { "pnpm-workspace.yaml": manifest });
    const rootOnly = index(t, root, "base");
    assert.deepEqual(rootOnly.result.layers.base, {
      status: "failed",
      diagnostics: [{ code: "config-missing" }],
    });
    assert.match(rootOnly.stderr, /pnpm-workspace.yaml matches no workspace packages/);
  }
  writeTree(root, { "pnpm-workspace.yaml": "packages: ['**']\n" });
  check(index(t, root, "base,build"), ["nested/pkg/a.ts"], ["nested/pkg/tsconfig.json"]);
  writeTree(root, { "pnpm-workspace.yaml": "packages: [nested/*, linked]\n" });
  check(index(t, root, "base,build"), ["nested/pkg/a.ts"], ["nested/pkg/tsconfig.json"]);
});

test("pnpm discovers linked members once and applies exclusions to their workspace paths", (t) => {
  const root = scratch(t);
  writeTree(root, {
    "physical/pkg/package.json": '{"name":"pkg"}',
    "physical/pkg/tsconfig.json": '{"files":["item.ts"]}',
    "physical/pkg/item.ts": "export const item = 1;\n",
  });
  fs.mkdirSync(path.join(root, "packages"));
  for (const alias of ["z", "a"]) {
    fs.symlinkSync("../physical/pkg", path.join(root, "packages", alias));
  }
  fs.symlinkSync("physical", path.join(root, "linked-container"));

  for (const [globs, member] of [
    ["packages/*", "packages/a"],
    ["packages/**, '!packages/a'", "packages/z"],
    ["packages/*, physical/*", "physical/pkg"],
    ["linked-container/*", "linked-container/pkg"],
  ] as const) {
    writeTree(root, { "pnpm-workspace.yaml": `packages: [${globs}]\n` });
    check(index(t, root, "base,build"), [`${member}/item.ts`], [`${member}/tsconfig.json`]);
  }
});

test("workspace discovery skips dangling and cyclic links without hiding other packages", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "root");
  writeTree(root, {
    "package.json": '{"workspaces":["packages/**","packages/back","packages/outside"]}',
    "ordinary-file": "",
    "packages/ordinary/package.json": '{"name":"ordinary"}',
    "packages/ordinary/tsconfig.json": '{"files":["item.ts"]}',
    "packages/ordinary/item.ts": "export const item = 1;\n",
  });
  writeTree(dir, {
    "outside/package.json": '{"name":"outside"}',
    "outside/tsconfig.json": '{"files":["outside.ts"]}',
    "outside/outside.ts": 'export const wrong = "outside";\n',
  });
  for (const [name, to] of [
    ["a", "b"],
    ["b", "a"],
    ["back", ".."],
    ["dangling", "missing"],
    ["file", "../ordinary-file"],
    ["outside", "../../outside"],
  ] as const) {
    fs.symlinkSync(to, path.join(root, "packages", name));
  }
  check(
    index(t, root, "base,build"),
    ["packages/ordinary/item.ts"],
    ["packages/ordinary/tsconfig.json"],
  );
});

test("project references and workspace roots use one representative for a linked config", (t) => {
  const root = scratch(t);
  writeTree(root, {
    "pnpm-workspace.yaml": 'packages: ["packages/*"]',
    "packages/app/package.json": '{"name":"probe-app"}',
    "packages/app/tsconfig.json": '{"files":["app.ts"],"references":[{"path":"../z"}]}',
    "packages/app/app.ts": "export const app = 1;",
    "physical/ui/package.json": '{"name":"probe-ui"}',
    "physical/ui/tsconfig.json": '{"compilerOptions":{"composite":true},"files":["index.ts"]}',
    "physical/ui/index.ts": "export const item = 1;",
  });
  for (const alias of ["a", "z"]) {
    fs.symlinkSync("../physical/ui", path.join(root, "packages", alias));
  }

  check(
    index(t, root, "base,build"),
    ["packages/a/index.ts", "packages/app/app.ts"],
    ["packages/a/tsconfig.json", "packages/app/tsconfig.json"],
  );

  writeTree(root, { "pnpm-workspace.yaml": 'packages: ["packages/*", "physical/*"]' });
  check(
    index(t, root, "base,build"),
    ["physical/ui/index.ts", "packages/app/app.ts"],
    ["packages/app/tsconfig.json", "physical/ui/tsconfig.json"],
  );

  writeTree(root, {
    "tsconfig.json":
      '{"files":["root.ts"],"references":[{"path":"packages/app"},{"path":"packages/a"}]}',
    "root.ts": "export const entry = 1;",
  });
  check(
    index(t, root, "base,build"),
    ["packages/a/index.ts", "packages/app/app.ts", "root.ts"],
    ["packages/a/tsconfig.json", "packages/app/tsconfig.json", "tsconfig.json"],
  );
});

test("a workspace manifest must be a file inside the root", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "root");
  writeTree(root, { "src/a.ts": "export const a = 1;\n" });
  writeTree(dir, { "workspace.yaml": "packages: []" });
  fs.symlinkSync(path.join(dir, "workspace.yaml"), path.join(root, "pnpm-workspace.yaml"));
  const indexed = index(t, root, "base");
  assert.deepEqual(indexed.result.layers.base, {
    status: "failed",
    diagnostics: [{ code: "config-invalid" }],
  });
  assert.match(indexed.stderr, /pnpm-workspace.yaml is not a file inside the root/);
});

test("jsconfig can index a Svelte project alongside an empty reference", (t) => {
  const root = scratch(t);
  writeTree(root, {
    "jsconfig.json":
      '{"compilerOptions":{"allowJs":false},"include":["*.ts","*.svelte"],"references":[{"path":"empty"}]}',
    "empty/tsconfig.json": '{"include":["src"]}',
    "a.ts": "export const a = 1;\n",
    "Badge.svelte": "<script>export let label;</script>\n<span>{label}</span>\n",
  });
  const indexed = index(t, root, "base");
  assert.deepEqual(indexed.result.layers.base, {
    status: "ok",
    skipped: [{ file: "Badge.svelte", code: "unsupported-document" }],
  });
});

test("jsconfig reports a child indexer failure when every file exceeds the size limit", (t) => {
  const root = scratch(t);
  writeTree(root, {
    "jsconfig.json": '{"files":["large.js"]}',
    "large.js": `export const large = "${"x".repeat(1_000_001)}";\n`,
  });
  const indexed = index(t, root, "base");
  assert.deepEqual(indexed.result.layers.base, {
    status: "failed",
    diagnostics: [{ code: "indexer-failed" }],
  });
  assert.match(indexed.stderr, /the indexer ended with status 1/);
  assert.deepEqual(fs.readdirSync(indexed.out), ["result.json"]);
});

for (const format of ['["packages/*/"]', '{"packages":["packages/*"],"nohoist":[]}']) {
  test(`package.json workspaces can use ${format}`, (t) => {
    const root = scratch(t);
    writeTree(root, {
      "package.json": `{"name":"root","workspaces":${format}}`,
      "packages/app/package.json": '{"name":"app"}',
      "packages/app/tsconfig.json": '{"files":["a.ts"],"references":[{"path":"../lib"}]}',
      "packages/app/a.ts": "export const a = 1;\n",
      "packages/lib/package.json": '{"name":"lib"}',
      "packages/lib/tsconfig.json": '{"files":["b.ts"]}',
      "packages/lib/b.ts": "export const b = 1;\n",
    });
    check(
      index(t, root, "base,build"),
      ["packages/lib/b.ts", "packages/app/a.ts"],
      ["packages/app/tsconfig.json", "packages/lib/tsconfig.json"],
    );
  });
}

test("a conventional root tsconfig wins over jsconfig and workspace manifests", (t) => {
  const root = scratch(t);
  writeTree(root, {
    "tsconfig.json": '{"files":["a.ts"]}',
    "a.ts": "export const a = 1;\n",
    "jsconfig.json": '{"compilerOptions":{"invalid":true}}',
    "pnpm-workspace.yaml": "packages: false",
    "package.json": '{"workspaces":false}',
  });
  check(index(t, root, "base,build"), ["a.ts"], ["tsconfig.json"]);
});

for (const [files, code, message] of [
  [
    { "pnpm-workspace.yaml": 'packages: ["absent/*"]' },
    "config-missing",
    /matches no workspace packages/,
  ],
  [{ "pnpm-workspace.yaml": "packages: []" }, "config-missing", /matches no workspace packages/],
  [
    { "package.json": '{"workspaces":["*"]}', "app/package.json": "{}" },
    "config-missing",
    /matches no packages with a tsconfig/,
  ],
  [
    { "package.json": '{"name":"plain"}', "src/a.js": "export const a = 1;\n" },
    "config-missing",
    /no jsconfig.json or workspace/,
  ],
  [{ "package.json": "null" }, "config-invalid", /package.json: expected a mapping/],
  [
    { "package.json": '{"workspaces":[null]}' },
    "config-invalid",
    /package.json: expected an array of package globs/,
  ],
  [
    {
      "package.json": '{"workspaces":["app"]}',
      "app/package.json": "{}",
      "app/jsconfig.json": '{"include":["src"]}',
    },
    "config-empty",
    /selects no file/,
  ],
  [
    {
      "package.json": '{"workspaces":["app"]}',
      "app/package.json": "{}",
      "app/jsconfig.json": '{"compilerOptions":{"bad":true}}',
    },
    "config-invalid",
    /app\/jsconfig.json: Unknown compiler option/,
  ],
  [
    { "jsconfig.json": '{"compilerOptions":{"bad":true}}' },
    "config-invalid",
    /jsconfig.json: Unknown compiler option/,
  ],
  [
    { "jsconfig.json": '{"compilerOptions":true}', "src/a.js": "export const a = 1;\n" },
    "config-invalid",
    /Compiler option 'compilerOptions' requires a value of type object/,
  ],
  [{ "pnpm-workspace.yaml": "packages: [not closed" }, "config-invalid", /pnpm-workspace.yaml:/],
  [{ "pnpm-workspace.yaml": "packages: null" }, "config-invalid", /expected an array/],
  [{ "package.json": '{"workspaces":["../outside"]}' }, "config-invalid", /invalid package glob/],
] as const) {
  test(`reports ${code} for ${JSON.stringify(files)}`, (t) => {
    const root = scratch(t);
    writeTree(root, files);
    const indexed = index(t, root, "base");
    assert.deepEqual(indexed.result.layers.base, { status: "failed", diagnostics: [{ code }] });
    assert.match(indexed.stderr, message);
    assert.deepEqual(fs.readdirSync(indexed.out), ["result.json"]);
  });
}
