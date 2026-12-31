// Svelte components, indexed with the pinned scip-typescript through the pinned svelte2tsx.

import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
import { base, project } from "../base/support.ts";
import { rows } from "../syntax/support.ts";
import { index, PINNED_INDEXER, readJson, schemaErrors, scratch } from "../support/world.ts";
import { occurrences, sites } from "./support.ts";

const MATH = "export const total = 3;\nexport function format(n: number) { return `${n}`; }\n";

const CARD = [
  '<script module lang="ts">',
  '  export const kind = "card";',
  "</script>",
  '<script lang="ts">',
  '  import { format, total } from "./math";',
  "  interface Props { label: string; onpick(): void }",
  "  let { label, onpick }: Props = $props();",
  "  let open = $state(false);",
  "  function toggle() { open = !open; format(total); }",
  "</script>",
  "",
  '<p title="한글">한글 😀 {format(total)} {label}</p>',
  "<button onclick={toggle} class:open disabled={!open}>{kind}</button>",
  "",
].join("\n");

const LIST = [
  '<script lang="ts">',
  '  import Card from "./Card.svelte";',
  '  import * as parts from "./parts";',
  '  const items = [{ id: 1, name: "a" }];',
  "</script>",
  "{#each items as item (item.id)}",
  "  <Card label={item.name} onpick={() => {}} />",
  "{/each}",
  "<parts.Card label={`x`} onpick={() => {}} />",
  "",
].join("\n");

const files = {
  "src/math.ts": MATH,
  "src/Card.svelte": CARD,
  "src/List.svelte": LIST,
  "src/parts.ts": 'export { default as Card } from "./Card.svelte";\n',
};

test("a component's definitions and references are at the tokens it wrote", (t) => {
  const root = project(t, files);
  const indexed = index(t, root, "base");
  assert.deepEqual(base(indexed), { status: "ok" });
  const card = occurrences(root, indexed.out, "src/Card.svelte");
  const own = (name: string) => `src/\`Card.svelte\`/${name}`;
  assert.deepEqual(sites(card, true), [
    `1:15 kind ${own("kind.")}`,
    `5:12 Props ${own("Props#")}`,
    `5:20 label ${own("Props#label.")}`,
    `5:35 onpick ${own("Props#onpick().")}`,
    `7:6 open ${own("open.")}`,
    `8:11 toggle ${own("toggle().")}`,
  ]);
  const math = (name: string) => `src/\`math.ts\`/${name}`;
  assert.deepEqual(sites(card, false), [
    `4:11 format ${math("format().")}`,
    `4:19 total ${math("total.")}`,
    `4:32 "./math" ${math("")}`,
    `6:8 label ${own("Props#label.")}`,
    `6:15 onpick ${own("Props#onpick().")}`,
    `6:25 Props ${own("Props#")}`,
    `8:22 open ${own("open.")}`,
    `8:30 open ${own("open.")}`,
    `8:36 format ${math("format().")}`,
    `8:43 total ${math("total.")}`,
    // Each Hangul syllable counts as one unit and the emoji as two.
    `11:21 format ${math("format().")}`,
    `11:28 total ${math("total.")}`,
    `12:17 toggle ${own("toggle().")}`,
    `12:31 open ${own("open.")}`,
    `12:47 open ${own("open.")}`,
    `12:54 kind ${own("kind.")}`,
  ]);
});

test("a component's tag and attributes refer to the component and its props", (t) => {
  const root = project(t, files);
  const list = occurrences(root, index(t, root, "base").out, "src/List.svelte");
  const written = sites(list, false).filter((site) => site.includes("Card.svelte"));
  assert.deepEqual(written, [
    "1:9 Card src/`Card.svelte`/",
    '1:19 "./Card.svelte" src/`Card.svelte`/',
    "6:3 Card src/`Card.svelte`/",
    "6:8 label src/`Card.svelte`/Props#label.",
    "6:26 onpick src/`Card.svelte`/Props#onpick().",
    "8:7 Card src/`Card.svelte`/",
    "8:12 label src/`Card.svelte`/Props#label.",
    "8:24 onpick src/`Card.svelte`/Props#onpick().",
  ]);
});

test("an attribute and a generated name define nothing", (t) => {
  const root = project(t, {
    "src/a.ts": "export const a = 1;\n",
    "src/All.svelte": [
      "<script>",
      '  import Any from "./Any.svelte";',
      "  let value = 1, node, client = { on: 1 };",
      "  let { on: loose } = client;",
      "</script>",
      "<svelte:window bind:innerWidth={value} />",
      '<div {client} class="k" id={`x`} style:top={value} data-x={value} bind:this={node}></div>',
      '<Any {client} title="t" --x="1" bind:value on:close={() => value} let:item>{item}</Any>',
      '<slot name="s" {client} v={value} />',
      "<svelte:component this={Any} title='q' options={{ mode: 1 }} />",
      "{#each { length: 3 } as _}{loose}{/each}",
      "",
    ].join("\n"),
    "src/Any.svelte": "<script>export let value;</script>\n<slot item={value} />\n",
  });
  const indexed = index(t, root, "base");
  const all = occurrences(root, indexed.out, "src/All.svelte");
  const own = (name: string) => `src/\`All.svelte\`/${name}`;
  assert.deepEqual(sites(all, true), [
    `2:6 value ${own("value.")}`,
    `2:17 node ${own("node.")}`,
    `2:23 client ${own("client.")}`,
    `2:34 on ${own("on0:")}`,
    `9:50 mode ${own("mode0:")}`,
    `10:9 length ${own("length0:")}`,
  ]);
  // Every name that is recorded is one the file holds where the index says.
  for (const { text, symbol } of all) {
    assert.match(text, /^[\w$]+$|^"\.\/Any\.svelte"$/, symbol);
    assert.doesNotMatch(symbol, /__sveltets|\$\$/);
  }
});

test("`export let` and the attribute that sets it are one definition", (t) => {
  const root = project(t, {
    "src/Old.svelte":
      '<script lang="ts">\n  export let size = 1;\n  $: twice = size * 2;\n</script>\n{size}{twice}\n',
    "src/Use.svelte":
      '<script lang="ts">\n  import Old from "./Old.svelte";\n</script>\n<Old size={2} />\n',
  });
  const indexed = index(t, root, "base");
  const old = occurrences(root, indexed.out, "src/Old.svelte");
  assert.deepEqual(sites(old, true), [
    "1:13 size src/`Old.svelte`/Props#size.",
    "2:5 twice src/`Old.svelte`/twice.",
  ]);
  assert.deepEqual(sites(old, false), [
    "2:13 size src/`Old.svelte`/Props#size.",
    "4:1 size src/`Old.svelte`/Props#size.",
    "4:7 twice src/`Old.svelte`/twice.",
  ]);
  const use = sites(occurrences(root, indexed.out, "src/Use.svelte"), false);
  assert.ok(use.includes("3:5 size src/`Old.svelte`/Props#size."), use.join("\n"));
});

test("a prop without a written type is defined where the component takes it", (t) => {
  const uses = '<script>\n  import A from "./A.svelte";\n</script>\n<A one="1" two="2" />\n';
  const takes = "let { one, two: second = 2, ...rest } = $props();";
  const written = "/** @type {{ one: string, two?: number }} */ let { one, two } = $props();";
  const prop = (name: string) => `src/\`A.svelte\`/Props#${name}.`;
  for (const [script, one, two] of [
    [`<script lang="ts">${takes}`, "0:24", "0:29"],
    [`<script>${takes}`, "0:14", "0:19"],
    [`<script>${written}`, "0:21", "0:34"],
  ] as const) {
    const root = project(t, {
      "src/a.ts": "export const a = 1;\n",
      "src/A.svelte": `${script}</script>\n{one}\n`,
      "src/B.svelte": uses,
    });
    const indexed = index(t, root, "base");
    const found = occurrences(root, indexed.out, "src/A.svelte");
    const defined = [`${one} one ${prop("one")}`, `${two} two ${prop("two")}`];
    assert.deepEqual(sites(found, true), defined, script);
    // The token that defines a prop does not refer to it as well.
    for (const at of [one, two]) {
      assert.ok(!sites(found, false).some((site) => site.startsWith(`${at} `)), script);
    }
    const attributes = sites(occurrences(root, indexed.out, "src/B.svelte"), false).slice(-2);
    assert.deepEqual(attributes, [`3:3 one ${prop("one")}`, `3:11 two ${prop("two")}`], script);
  }
});

test("a store's value refers to the store, and Svelte's own names to nothing", (t) => {
  const root = project(t, {
    "src/stores.ts": [
      "interface Store { subscribe(run: (value: number) => void): () => void }",
      "declare const make: () => { count: Store };",
      "export const stores = make();",
      "export const total = stores.count;",
      "",
    ].join("\n"),
    "src/Uses.svelte": [
      '<script lang="ts">',
      '  import { stores, total } from "./stores";',
      "  const { count } = stores;",
      "</script>",
      "{$count}{$total}{$missing}{$$slots.x}",
      "<p {...$$props} {...$$restProps}></p>",
      "",
    ].join("\n"),
  });
  const found = occurrences(root, index(t, root, "base").out, "src/Uses.svelte");
  const count = found.find(({ at }) => at === "2:10")!;
  assert.ok(count.defines);
  assert.deepEqual(
    found.filter(({ at }) => /^[45]:/.test(at)).map(({ text, symbol }) => [text, symbol]),
    [
      ["$count", count.symbol],
      ["$total", "src/`stores.ts`/total."],
    ],
  );
});

test("a name that both scripts declare is two definitions", (t) => {
  const root = project(t, {
    "src/Both.svelte": [
      "<script module>",
      "  let a = 1; function f() { return a; }",
      "</script>",
      "<script>",
      "  let a = 2; function f() { return a; }",
      "</script>",
      "{a}{f()}",
      "",
    ].join("\n"),
  });
  const found = occurrences(root, index(t, root, "base").out, "src/Both.svelte");
  assert.deepEqual(sites(found, true), [
    "1:6 a src/`Both.svelte`/a.",
    "1:22 f src/`Both.svelte`/f().",
    "4:6 a src/`Both.svelte`/instance:a.",
    "4:22 f src/`Both.svelte`/instance:f().",
  ]);
  assert.deepEqual(sites(found, false), [
    "1:35 a src/`Both.svelte`/a.",
    "4:35 a src/`Both.svelte`/instance:a.",
    "6:1 a src/`Both.svelte`/instance:a.",
    "6:4 f src/`Both.svelte`/instance:f().",
  ]);
});

test("a component that does not transform is reported and leaves the other files whole", (t) => {
  const root = project(t, {
    ...files,
    "src/Broken.svelte": '<script lang="ts">export const lost = 1;</script>\n<b>{1 +</b>\n',
    "src/Unclosed.svelte": "<div><p>text</div>{#if a}\n",
    "src/use.ts": 'import Broken from "./Broken.svelte";\nexport const used = Broken;\n',
  });
  const indexed = index(t, root);
  assert.deepEqual(base(indexed), {
    status: "ok",
    skipped: ["src/Broken.svelte", "src/Unclosed.svelte"].map((file) => ({
      file,
      code: "component-transform-failed",
    })),
  });
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  assert.throws(() => occurrences(root, indexed.out, "src/Broken.svelte"));
  assert.deepEqual(
    occurrences(root, indexed.out, "src/Card.svelte"),
    occurrences(root, index(t, project(t, files)).out, "src/Card.svelte"),
  );
  const use = occurrences(root, indexed.out, "src/use.ts");
  assert.deepEqual(sites(use, true), ["1:13 used src/`use.ts`/used."]);
  // What depends on the component is known, and only what the component holds is not.
  assert.deepEqual(sites(use, false), [
    "0:7 Broken src/`Broken.svelte`/",
    '0:19 "./Broken.svelte" src/`Broken.svelte`/',
    "1:20 Broken src/`Broken.svelte`/",
  ]);
});

// Runs the pinned indexer after `edit`, a function's source, changed the decoded source map of
// each component. It is given the segments of the line that generates the import.
function withMaps(t: Parameters<typeof scratch>[0], edit: string): string {
  const script = path.join(scratch(t), "indexer.mjs");
  const svelte = path.join(path.dirname(PINNED_INDEXER), "Svelte.js");
  fs.writeFileSync(
    script,
    `import { decode, encode } from ${JSON.stringify(import.meta.resolve("@jridgewell/sourcemap-codec"))};
import { componentFormats } from ${JSON.stringify(svelte)};
const [format] = componentFormats;
const { transform } = format;
format.transform = (file, text) => {
  const { code, map } = transform(file, text);
  const lines = decode(map.mappings);
  const at = code.split("\\n").findIndex((line) => line.startsWith("import"));
  lines[at] = (${edit})(lines[at]);
  return { code, map: { ...map, mappings: encode(lines) } };
};
process.argv[1] = ${JSON.stringify(PINNED_INDEXER)};
await import(${JSON.stringify(PINNED_INDEXER)});
`,
  );
  return script;
}

test("a token with two origins is left out and its component reported", (t) => {
  const root = project(t, {
    "src/a.ts": "export const a = 1;\n",
    "src/Two.svelte": '<script lang="ts">\n  import { a } from "./a";\n</script>\n{a}\n',
  });
  const plain = index(t, root, "base");
  assert.deepEqual(base(plain), { status: "ok" });
  const tokens = (out: string) => sites(occurrences(root, out, "src/Two.svelte"), false);
  assert.deepEqual(tokens(plain.out), [
    "1:11 a src/`a.ts`/a.",
    '1:20 "./a" src/`a.ts`/',
    "3:1 a src/`a.ts`/a.",
  ]);
  const second = withMaps(
    t,
    "(line) => line.flatMap(([at, file, row, column]) => [[at, file, row, column], [at, file, row + 1, column]])",
  );
  const ambiguous = index(t, root, "base", second);
  assert.deepEqual(base(ambiguous), {
    status: "ok",
    skipped: [{ file: "src/Two.svelte", code: "component-mapping-ambiguous" }],
  });
  assert.deepEqual(tokens(ambiguous.out), ["3:1 a src/`a.ts`/a."]);
});

test("generated text between two mapped positions has no position", (t) => {
  const root = project(t, {
    "src/a.ts": "export const a = 1;\n",
    "src/Gap.svelte": '<script lang="ts">\n  import { a } from "./a";\n</script>\n{a}\n',
  });
  const dropped = withMaps(t, "(line) => line.slice(0, 1)");
  const indexed = index(t, root, "base", dropped);
  assert.deepEqual(base(indexed), { status: "ok" });
  assert.deepEqual(sites(occurrences(root, indexed.out, "src/Gap.svelte"), false), [
    "3:1 a src/`a.ts`/a.",
  ]);
});

test("Svelte itself is the project's own, and unresolved when it is not installed", (t) => {
  const component = {
    "src/Tick.svelte":
      '<script>\n  import { tick } from "svelte";\n  let n = $state(0);\n</script>\n{n}{tick()}\n',
  };
  const without = project(t, component);
  const missing = index(t, without, "base");
  assert.deepEqual(missing.result.unresolved_modules, [["src/Tick.svelte", 1, 23, 1, 31]]);
  assert.deepEqual(
    occurrences(without, missing.out, "src/Tick.svelte").filter(({ package: name }) =>
      name.startsWith("svelte"),
    ),
    [],
  );

  const root = project(t, {
    ...component,
    "node_modules/svelte/package.json":
      '{"name":"svelte","version":"5.0.7","types":"./types/index.d.ts"}',
    "node_modules/svelte/types/index.d.ts":
      'declare module "svelte" { export function tick(): Promise<void>; }\n' +
      "declare function $state<T>(initial: T): T;\n",
  });
  const installed = index(t, root, "base");
  assert.equal(installed.result.unresolved_modules, undefined);
  assert.deepEqual(
    occurrences(root, installed.out, "src/Tick.svelte")
      .filter(({ package: name }) => name.startsWith("svelte"))
      .map(({ at, text, package: name }) => `${at} ${text} ${name}`),
    [
      "1:11 tick svelte 5.0.7",
      '1:23 "svelte" svelte 5.0.7',
      "2:10 $state svelte 5.0.7",
      "4:4 tick svelte 5.0.7",
    ],
  );
});

test("the syntax layer reads the scripts and marks markup with code as unknown", (t) => {
  const root = project(t, files);
  const { out, result } = index(t, root);
  assert.deepEqual(result.layers.syntax, { status: "ok" });
  const written = rows(out);
  for (const row of written) assert.deepEqual(schemaErrors("syntax-fact.schema.json", row), []);
  const at = (line: number, col: number) =>
    written.find(
      (row) =>
        row.row === undefined &&
        JSON.stringify(row.anchor) === JSON.stringify({ file: "src/Card.svelte", line, col }),
    );
  assert.deepEqual(at(0, 0), {
    anchor: { file: "src/Card.svelte", line: 0, col: 0 },
    body: [0, 0, 13, 0],
    outline: [
      { k: "call", range: [6, 33, 6, 41], callee: [6, 33, 6, 39] },
      { k: "opaque", range: [11, 0, 12, 68] },
    ],
  });
  assert.deepEqual(at(8, 11), {
    anchor: { file: "src/Card.svelte", line: 8, col: 11 },
    body: [8, 2, 8, 52],
    outline: [{ k: "call", range: [8, 36, 8, 49], callee: [8, 36, 8, 42] }],
  });
  const card = "scip-typescript npm probe 1.0.0 src/`Card.svelte`/";
  assert.deepEqual(
    written.filter((row) => row.row === "renders"),
    [
      {
        row: "renders",
        file: "src/List.svelte",
        sites: [
          { range: [6, 3, 6, 7], symbol: card },
          { range: [8, 7, 8, 11], symbol: card },
        ],
      },
    ],
  );
  assert.deepEqual(
    written.filter((row) => row.row === "identity").map(({ anchor, name }) => ({ anchor, name })),
    [
      { anchor: { file: "src/List.svelte", line: 3, col: 19 }, name: "id" },
      { anchor: { file: "src/List.svelte", line: 3, col: 26 }, name: "name" },
    ],
  );
});

test("markup is unknown up to a script or style between it", (t) => {
  const root = project(t, {
    "src/a.ts": "export const a = 1;\n",
    "src/A.svelte":
      "{1 + 1}<b>{2}</b>\n<style>b { color: red }</style>\n<p>plain</p>\n{3}\n<script>let a;</script>{a}\n",
  });
  const row = rows(index(t, root).out).find(
    ({ anchor }) => JSON.stringify(anchor) === '{"file":"src/A.svelte","line":0,"col":0}',
  );
  assert.deepEqual(row?.outline, [
    { k: "opaque", range: [0, 0, 0, 17] },
    { k: "opaque", range: [3, 0, 3, 3] },
    { k: "opaque", range: [4, 23, 4, 26] },
  ]);
});

test("a style in another language than CSS leaves the rest of the component readable", (t) => {
  const style =
    '<style lang="scss">\n  $wide: 4px;\n  // {note}\n  .a { &:hover { top: $wide } }\n</style>';
  const root = project(t, {
    "src/a.ts": "export const a = 1;\n",
    "src/A.svelte": `<script>let a = 1;</script>\n${style}\n{a}\n`,
  });
  const indexed = index(t, root);
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const row = rows(indexed.out).find(
    ({ anchor }) => JSON.stringify(anchor) === '{"file":"src/A.svelte","line":0,"col":0}',
  );
  assert.deepEqual(row?.outline, [{ k: "opaque", range: [6, 0, 6, 3] }]);
});

test("a component that only Svelte's parser rejects has no syntax row", (t) => {
  const root = project(t, {
    "src/a.ts": "export const a = 1;\n",
    "src/A.svelte": "<script>let = ;</script>\n",
  });
  const indexed = index(t, root);
  assert.deepEqual(base(indexed), { status: "ok" });
  assert.deepEqual(indexed.result.layers.syntax, {
    status: "ok",
    skipped: [{ file: "src/A.svelte", code: "parse-failed" }],
  });
  assert.ok(
    rows(indexed.out).every(({ anchor }) => (anchor as { file: string }).file === "src/a.ts"),
  );
});

test("the output names the transformer and is the same on every run", (t) => {
  const root = project(t, files);
  const [first, second] = [index(t, root), index(t, root)];
  for (const name of fs.readdirSync(first.out)) {
    assert.deepEqual(
      fs.readFileSync(path.join(first.out, name)),
      fs.readFileSync(path.join(second.out, name)),
      name,
    );
  }
  const lock = readJson(path.resolve(import.meta.dirname, "../../package-lock.json")) as {
    packages: Record<string, { version: string }>;
  };
  assert.deepEqual(first.result.tools?.at(-1), {
    name: "svelte2tsx",
    version: lock.packages["node_modules/svelte2tsx"]!.version,
  });
});
