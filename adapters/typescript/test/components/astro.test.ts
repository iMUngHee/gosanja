// Astro components, indexed with the pinned scip-typescript through the pinned astro2tsx.

import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";
import { base, project } from "../base/support.ts";
import { rows } from "../syntax/support.ts";
import { index, PINNED_INDEXER, schemaErrors, scratch } from "../support/world.ts";
import { occurrences, sites } from "./support.ts";

const LIB = "export const total = 3;\nexport function format(n: number) { return `${n}`; }\n";

const PAGE = [
  "---",
  "// 한글 😀",
  'import Badge from "./Badge.svelte";',
  'import Card from "./Card.astro";',
  'import { format, total } from "./lib";',
  "interface Props { title: string }",
  "const { title } = Astro.props;",
  "const shown = [1].map((n) => format(n));",
  "if (!title) return Astro.redirect('/');",
  "---",
  "<!-- {gone} -->",
  "<p>안녕 😀 {format(total)}</p>",
  "<Card title={title} {shown} class:list={['a']}>",
  "  {shown.map((s) => <Badge label={s} client:load />)}",
  "  <Fragment set:html={title} />",
  "</Card>",
  "",
].join("\n");

const CARD = [
  "---",
  "export interface Props { title: string; shown?: string[] }",
  "const { title } = Astro.props;",
  "---",
  "<h1>{title}</h1><slot />",
  "",
].join("\n");

const files = {
  "src/lib.ts": LIB,
  "src/Page.astro": PAGE,
  "src/Card.astro": CARD,
  "src/Badge.svelte":
    '<script lang="ts">\n  let { label }: { label: string } = $props();\n</script>\n{label}\n',
};

const page = (name: string) => `src/\`Page.astro\`/${name}`;
const card = (name: string) => `src/\`Card.astro\`/${name}`;
const badge = (name: string) => `src/\`Badge.svelte\`/${name}`;
const lib = (name: string) => `src/\`lib.ts\`/${name}`;

test("a component's definitions and references are at the tokens it wrote", (t) => {
  const root = project(t, files);
  const indexed = index(t, root, "base");
  assert.deepEqual(base(indexed), { status: "ok" });
  const found = occurrences(root, indexed.out, "src/Page.astro");
  assert.deepEqual(sites(found, true), [
    `5:10 Props ${page("Props#")}`,
    `5:18 title ${page("Props#title.")}`,
    `6:8 title ${page("title.")}`,
    `7:6 shown ${page("shown.")}`,
  ]);
  assert.deepEqual(
    sites(found, false).filter((site) => !site.includes("lib.es")),
    [
      `2:7 Badge ${badge("")}`,
      `2:18 "./Badge.svelte" ${badge("")}`,
      `3:7 Card ${card("")}`,
      `3:17 "./Card.astro" ${card("")}`,
      `4:9 format ${lib("format().")}`,
      `4:17 total ${lib("total.")}`,
      `4:30 "./lib" ${lib("")}`,
      `7:29 format ${lib("format().")}`,
      `8:5 title ${page("title.")}`,
      // Each Hangul syllable counts as one unit and the emoji as two.
      `11:10 format ${lib("format().")}`,
      `11:17 total ${lib("total.")}`,
      `12:1 Card ${card("")}`,
      `12:6 title ${card("Props#title.")}`,
      `12:13 title ${page("title.")}`,
      // `{shown}` is the attribute and its value.
      `12:21 shown ${card("Props#shown.")}`,
      `12:21 shown ${page("shown.")}`,
      `13:3 shown ${page("shown.")}`,
      `13:21 Badge ${badge("")}`,
      `13:27 label ${badge("Props#label.")}`,
      `14:22 title ${page("title.")}`,
      `15:2 Card ${card("")}`,
    ],
  );
});

test("an attribute refers to the prop of a Svelte component, however it declares it", (t) => {
  const root = project(t, {
    "src/a.ts": "export const a = 1;\n",
    "src/Rune.svelte": "<script>let { size } = $props();</script>\n{size}\n",
    "src/Old.svelte": '<script lang="ts">export let size = 1;</script>\n{size}\n',
    "src/Js.svelte": "<script>export let size = 1;</script>\n{size}\n",
    "src/Page.astro": [
      "---",
      'import Rune from "./Rune.svelte";',
      'import Old from "./Old.svelte";',
      'import Js from "./Js.svelte";',
      "---",
      "<Rune size={2} other />",
      '<Old size={2} client:only="svelte" />',
      "<Js size={2} />",
      "",
    ].join("\n"),
  });
  const found = occurrences(root, index(t, root, "base").out, "src/Page.astro");
  assert.deepEqual(sites(found, true), []);
  assert.deepEqual(
    sites(found, false).filter((site) => /^[5-7]:/.test(site)),
    [
      "5:1 Rune src/`Rune.svelte`/",
      "5:6 size src/`Rune.svelte`/Props#size.",
      "6:1 Old src/`Old.svelte`/",
      "6:5 size src/`Old.svelte`/Props#size.",
      "7:1 Js src/`Js.svelte`/",
      "7:4 size src/`Js.svelte`/Props#size.",
    ],
  );
});

test("each bundled script is a module of its own in the component", (t) => {
  const script = (name: string) =>
    `<script>\n  const note = 1;\n  class ${name} { read() { return note; } }\n  new ${name}().read();\n</script>\n`;
  const root = project(t, {
    "src/lib.ts": LIB,
    "src/boot.ts": "document.title = '';\nexport {};\n",
    "src/A.astro": `---\nimport { total } from "./lib";\nconst note = total;\n---\n{note}\n${script("Menu")}`,
    "src/B.astro": [
      script("Menu") + '<script src="./boot"></script>',
      '<script>\n  import { total } from "./lib";\n  import "./gone";\n  total;\n</script>',
      '<script is:inline>total;</script><script is:inline src="./boot.ts"></script>',
      "",
    ].join("\n"),
  });
  const indexed = index(t, root, "base");
  assert.deepEqual(base(indexed), { status: "ok" });
  const own = (file: string, name: string) => `src/\`${file}.astro\`/${name}`;
  const menu = (file: string, line: number) => ({
    defines: [
      `${line}:8 note ${own(file, "script-0:note.")}`,
      `${line + 1}:8 Menu ${own(file, "script-0:Menu#")}`,
      `${line + 1}:15 read ${own(file, "script-0:Menu#read().")}`,
    ],
    refers: [
      `${line + 1}:31 note ${own(file, "script-0:note.")}`,
      `${line + 2}:6 Menu ${own(file, "script-0:Menu#")}`,
      `${line + 2}:13 read ${own(file, "script-0:Menu#read().")}`,
    ],
  });
  const a = occurrences(root, indexed.out, "src/A.astro");
  assert.deepEqual(sites(a, true), [`2:6 note ${own("A", "note.")}`, ...menu("A", 6).defines]);
  assert.deepEqual(sites(a, false).slice(-4), [
    `4:1 note ${own("A", "note.")}`,
    ...menu("A", 6).refers,
  ]);
  const b = occurrences(root, indexed.out, "src/B.astro");
  assert.deepEqual(sites(b, true), menu("B", 1).defines);
  assert.deepEqual(sites(b, false), [
    ...menu("B", 1).refers,
    '5:12 "./boot" src/`boot.ts`/',
    `7:11 total ${lib("total.")}`,
    `7:24 "./lib" ${lib("")}`,
    `9:2 total ${lib("total.")}`,
  ]);
  assert.deepEqual(indexed.result.unresolved_modules, [["src/B.astro", 8, 9, 8, 17]]);
});

test("a script tag with `src` alone is an import of the file that it names", (t) => {
  const root = project(t, {
    "src/boot.ts": "document.title = '';\nexport {};\n",
    "src/A.astro": [
      '<script src="./boot" />',
      "<script",
      "src = './boot'",
      "></script>",
      "{true && <script src='./boot'></script>}",
      "<script>const [here] = [1]; here;</script>",
      '<script src="./boot" async></script>',
      "<b>{/* note */}</b><script></script>",
      "<script src=./boot></script>",
      '<script src="./boot?a&amp;b"></script>',
      "",
    ].join("\n"),
  });
  const { out, result } = index(t, root);
  assert.deepEqual(result.unresolved_modules, undefined);
  const found = occurrences(root, out, "src/A.astro");
  assert.deepEqual(
    sites(found, false).filter((site) => site.includes("boot")),
    ['0:12 "./boot" src/`boot.ts`/', "2:6 './boot' src/`boot.ts`/", "4:21 './boot' src/`boot.ts`/"],
  );
  assert.deepEqual(sites(found, true), ["5:15 here src/`A.astro`/script-3:here."]);
  // The last two names are not the text that an import would have in their place.
  const start = JSON.stringify({ file: "src/A.astro", line: 0, col: 0 });
  const module = rows(out).find(({ anchor }) => JSON.stringify(anchor) === start);
  assert.deepEqual(module?.outline, [
    { k: "opaque", range: [4, 0, 4, 40] },
    { k: "opaque", range: [8, 0, 9, 38] },
  ]);
});

test("every recorded name is one that the component wrote", (t) => {
  const root = project(t, {
    "src/a.ts": "export const a = 1;\n",
    // The generated component needs another name than the file's here.
    "src/index.astro": [
      "---",
      "const Index = 1, attrs = { id: 'x' }, many = <T,>(x: T) => x;",
      "export async function getStaticPaths() { return [{ params: { slug: 'a' } }]; }",
      "const { slug } = Astro.params;",
      "---",
      "{/* note */}<!-- note -->",
      '<a {...attrs} {Index} href=`/${slug}` onclick="go()" class:list={[{ on: many(true) }]}></a>',
      "<style define:vars={{ Index }}>a { top: var(--Index) }</style>",
      "<slot name='s' /><Unknown odd='1' />",
      "",
    ].join("\n"),
  });
  const indexed = index(t, root, "base");
  assert.deepEqual(base(indexed), { status: "ok" });
  const found = occurrences(root, indexed.out, "src/index.astro");
  for (const { text, symbol } of found) {
    assert.match(text, /^[\w$]+$/, symbol);
    assert.doesNotMatch(symbol, /ASTRO__|AstroComponent|_props|Fragment/);
    assert.notEqual(text, "odd", "an attribute that no type knows");
  }
  const own = (name: string) => `src/\`index.astro\`/${name}`;
  assert.deepEqual(sites(found, true), [
    `1:6 Index ${own("Index.")}`,
    `1:17 attrs ${own("attrs.")}`,
    `1:27 id ${own("id0:")}`,
    `1:38 many ${own("many.")}`,
    `2:22 getStaticPaths ${own("getStaticPaths().")}`,
    `2:51 params ${own("params0:")}`,
    `2:61 slug ${own("slug0:")}`,
    `3:8 slug ${own("slug.")}`,
    `6:68 on ${own("on0:")}`,
    `7:22 Index ${own("Index0:")}`,
  ]);
});

test("a component with a syntax error is reported and leaves the other files whole", (t) => {
  const root = project(t, {
    ...files,
    "src/Broken.astro": "---\nexport const lost = 1;\n---\n<b>{1 +</b>\n",
    "src/Fence.astro": "---\nconst a = 1;\n<b>{a}</b>\n",
    "src/use.ts": 'import Broken from "./Broken.astro";\nexport const used = Broken;\n',
  });
  const indexed = index(t, root);
  assert.deepEqual(base(indexed), {
    status: "ok",
    skipped: ["src/Broken.astro", "src/Fence.astro"].map((file) => ({
      file,
      code: "component-transform-failed",
    })),
  });
  assert.deepEqual(indexed.result.layers.syntax, { status: "ok" });
  const whole = index(t, project(t, files));
  for (const file of Object.keys(files)) {
    assert.deepEqual(
      occurrences(root, indexed.out, file),
      occurrences(root, whole.out, file),
      file,
    );
  }
  assert.deepEqual(sites(occurrences(root, indexed.out, "src/use.ts"), false), [
    "0:7 Broken src/`Broken.astro`/",
    '0:19 "./Broken.astro" src/`Broken.astro`/',
    "1:20 Broken src/`Broken.astro`/",
  ]);
});

test("a token with two origins is left out and its component reported", (t) => {
  const root = project(t, {
    "src/a.ts": "export const a = 1;\n",
    "src/Two.astro": '---\nimport { a } from "./a";\n---\n<p>{a}</p>\n',
  });
  const plain = index(t, root, "base");
  assert.deepEqual(base(plain), { status: "ok" });
  const tokens = (out: string) => sites(occurrences(root, out, "src/Two.astro"), false);
  assert.deepEqual(tokens(plain.out), [
    "1:9 a src/`a.ts`/a.",
    '1:18 "./a" src/`a.ts`/',
    "3:4 a src/`a.ts`/a.",
  ]);
  // The frontmatter's part once more, as if the template had it too.
  const script = path.join(scratch(t), "indexer.mjs");
  const formats = path.join(path.dirname(PINNED_INDEXER), "Svelte.js");
  fs.writeFileSync(
    script,
    `import { componentFormats } from ${JSON.stringify(formats)};
const format = componentFormats.find(({ extension }) => extension === ".astro");
const { transform } = format;
format.transform = (file, text) => {
  const transformed = transform(file, text);
  const [[at, length, , , kind]] = transformed.mappings;
  const twice = [at, length, text.indexOf("<p>"), length, kind];
  return { ...transformed, mappings: [...transformed.mappings, twice] };
};
process.argv[1] = ${JSON.stringify(PINNED_INDEXER)};
await import(${JSON.stringify(PINNED_INDEXER)});
`,
  );
  const ambiguous = index(t, root, "base", script);
  assert.deepEqual(base(ambiguous), {
    status: "ok",
    skipped: [{ file: "src/Two.astro", code: "component-mapping-ambiguous" }],
  });
  assert.deepEqual(tokens(ambiguous.out), ["3:4 a src/`a.ts`/a."]);
});

test("Astro's types are those of the project's own copy", (t) => {
  const root = project(t, {
    "src/a.ts": "export const a = 1;\n",
    "src/Card.astro": CARD,
    "node_modules/astro/package.json": '{"name":"astro","version":"5.0.7","types":"./index.d.ts"}',
    "node_modules/astro/index.d.ts":
      "export interface AstroGlobal<Props, Self = unknown, Params = unknown> { props: Props }\n",
  });
  const found = occurrences(root, index(t, root, "base").out, "src/Card.astro");
  assert.deepEqual(
    found
      .filter(({ at }) => at.startsWith("2:"))
      .map(({ at, text, symbol, package: name }) => `${at} ${text} ${name} ${symbol}`),
    [
      `2:8 title probe 1.0.0 ${card("title.")}`,
      `2:8 title probe 1.0.0 ${card("Props#title.")}`,
      "2:24 props astro 5.0.7 `index.d.ts`/AstroGlobal#props.",
    ],
  );
});

test("the syntax layer reads the scripts and marks markup with code as unknown", (t) => {
  const root = project(t, {
    ...files,
    "src/Mixed.astro": [
      "---",
      'import { format } from "./lib";',
      "format(1);",
      "---",
      "<html>",
      "  <p>plain</p><b onclick='go()'>x</b>",
      "  <main title={format(2)}>",
      "    <i>plain</i>",
      '    <script>import { format } from "./lib"; format(3);</script>',
      "    <u>{format(4)}</u>{format(5)}",
      "  </main>",
      '  <script type="application/json">{"a": 1}</script>',
      "</html>",
      "<style>b { top: 0 }</style>",
      "{1}",
      "{shown && <script>format(6);</script>}",
      "",
    ].join("\n"),
  });
  const { out, result } = index(t, root);
  assert.deepEqual(result.layers.syntax, { status: "ok" });
  const written = rows(out);
  for (const row of written) assert.deepEqual(schemaErrors("syntax-fact.schema.json", row), []);
  const module = (file: string) =>
    written.find((row) => JSON.stringify(row.anchor) === JSON.stringify({ file, line: 0, col: 0 }));
  assert.deepEqual(module("src/Mixed.astro"), {
    anchor: { file: "src/Mixed.astro", line: 0, col: 0 },
    body: [0, 0, 16, 0],
    outline: [
      { k: "call", range: [2, 0, 2, 9], callee: [2, 0, 2, 6] },
      { k: "opaque", range: [5, 14, 6, 26] },
      { k: "call", range: [8, 44, 8, 53], callee: [8, 44, 8, 50] },
      { k: "opaque", range: [9, 4, 9, 33] },
      { k: "opaque", range: [14, 0, 15, 18] },
      { k: "call", range: [15, 18, 15, 27], callee: [15, 18, 15, 24] },
      { k: "opaque", range: [15, 28, 15, 38] },
    ],
  });
  assert.deepEqual(
    written.filter((row) => row.row === "imports" && row.file === "src/Mixed.astro"),
    [
      {
        row: "imports",
        file: "src/Mixed.astro",
        sites: [
          [1, 9, 1, 15],
          [8, 21, 8, 27],
        ],
      },
    ],
  );
  const symbol = (name: string) => `scip-typescript npm probe 1.0.0 ${name}`;
  assert.deepEqual(
    written.filter((row) => row.row === "renders"),
    [
      {
        row: "renders",
        file: "src/Page.astro",
        sites: [
          { range: [12, 1, 12, 5], symbol: symbol(card("")) },
          { range: [13, 21, 13, 26], symbol: symbol(badge("")) },
        ],
      },
    ],
  );
});

test("a member of an object in a script has the name that it was given", (t) => {
  const root = project(t, {
    "src/a.ts": "export const a = 1;\n",
    "src/A.astro": [
      "---",
      "const own = { alpha: 1, script: 2 };",
      "---",
      '<script>const o = { alpha: 1, "be-ta": 2 };</script>',
      "",
    ].join("\n"),
  });
  const { out } = index(t, root);
  const own = (name: string) => `src/\`A.astro\`/${name}`;
  assert.deepEqual(sites(occurrences(root, out, "src/A.astro"), true), [
    `1:6 own ${own("own.")}`,
    `1:14 alpha ${own("alpha0:")}`,
    `1:24 script ${own("script0:")}`,
    `3:14 o ${own("script-0:o.")}`,
    `3:20 alpha ${own("script-0:alpha0:")}`,
    `3:30 "be-ta" ${own('script-0:`"be-ta"0`:')}`,
  ]);
  assert.deepEqual(
    rows(out)
      .filter((row) => row.row === "identity")
      .map(({ anchor, name }) => [name, anchor]),
    [
      ["alpha", { file: "src/A.astro", line: 1, col: 14 }],
      ["script", { file: "src/A.astro", line: 1, col: 24 }],
      ["alpha", { file: "src/A.astro", line: 3, col: 20 }],
      ["be-ta", { file: "src/A.astro", line: 3, col: 30 }],
    ],
  );
});

test("the output names the transformers and is the same on every run", (t) => {
  const root = project(t, files);
  const [first, second] = [index(t, root), index(t, root)];
  for (const name of fs.readdirSync(first.out)) {
    assert.deepEqual(
      fs.readFileSync(path.join(first.out, name)),
      fs.readFileSync(path.join(second.out, name)),
      name,
    );
  }
  assert.deepEqual(first.result.tools?.map(({ name }) => name).slice(2), [
    "svelte2tsx",
    "astro2tsx",
  ]);
});
