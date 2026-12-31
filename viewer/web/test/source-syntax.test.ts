import assert from "node:assert/strict";
import test from "node:test";
import { SourceSyntax } from "../src/data/source-syntax.ts";

// The colored words of each line, as `word:color`.
async function colors(path: string, text: string, start = 0, count?: number) {
  const lines = text.split("\n");
  const rows = await new SourceSyntax(path, text).window(
    start,
    count ?? lines.length,
  );
  return rows.map((row, index) =>
    row.map(
      ([from, to, name]) =>
        `${lines[start + index]!.slice(from, to)}:${name.replace("token-", "")}`,
    ),
  );
}

test("a Svelte component is colored in its scripts, tags and expressions", async () => {
  const text = [
    '<script lang="ts">',
    "  let { size = 1 }: Props = $props(); // note",
    "</script>",
    "<!-- let -->",
    "<p title=\"a {size > 1 ? 'b' : 2} c\">it's let {'}'}</p>",
    "{#if size > 1}{:else if true}{/if}",
    "<Card onclick={() => go({ a: 1 })}>new</ui.Card>",
    "<style>p { color: red }</style>{null}",
    "{unclosed",
  ].join("\n");
  assert.deepEqual(await colors("src/A.svelte", text), [
    ["script:type", '"ts":string'],
    [
      "let:keyword",
      "1:literal",
      "Props:type",
      "$props:function",
      "// note:comment",
    ],
    ["script:type"],
    ["<!-- let -->:comment"],
    [
      "p:type",
      '"a :string',
      "1:literal",
      "'b':string",
      "2:literal",
      ' c":string',
      "'}':string",
      "p:type",
    ],
    [
      "#if:keyword",
      "1:literal",
      ":else if:keyword",
      "true:literal",
      "/if:keyword",
    ],
    ["Card:type", "go:function", "1:literal", "ui.Card:type"],
    ["style:type", "style:type", "null:literal"],
    [],
  ]);
});

test("an Astro component is colored in its frontmatter and in elements of an expression", async () => {
  const text = [
    "---",
    'import Card from "./Card.astro";',
    "---",
    '<ul class="a" id=`b${1}`>',
    '  {[1].map((n) => <Card a="b" n={n}>it\'s {n + 2}</Card>)}',
    "</ul>",
  ].join("\n");
  const colored = [
    [],
    ["import:keyword", "from:keyword", '"./Card.astro":string'],
    [],
    ["ul:type", '"a":string', "`b:string", "1:literal", "`:string"],
    [
      "1:literal",
      "map:function",
      "Card:type",
      '"b":string',
      "2:literal",
      "Card:type",
    ],
    ["ul:type"],
  ];
  assert.deepEqual(await colors("src/A.astro", text), colored);
  // A window colors its own lines as the whole text does.
  assert.deepEqual(
    await colors("src/A.astro", text, 3, 2),
    colored.slice(3, 5),
  );
});

test("a tag that closes itself holds no code", async () => {
  const text = [
    '<svelte:head><script src="/a.js" /></svelte:head>',
    "<Script />",
    "<Style><p>{1}</p></Style>",
  ].join("\n");
  assert.deepEqual(await colors("src/A.svelte", text), [
    ["svelte:head:type", "script:type", '"/a.js":string', "svelte:head:type"],
    ["Script:type"],
    ["Style:type", "p:type", "1:literal", "p:type", "Style:type"],
  ]);
});

test("expressions close behind strings, comments and regular expressions", async () => {
  const text = [
    "{url.replace(/^https?:\\/\\//, '')}{1}",
    "{s.replace(/\\{/g, '')}{2}",
    "{'\\'}' + 3 /* } */}{4}",
    "{'http://a' + 5}{6 // }",
    "}{`}${{ a: 7 }}`}{8}",
    "<div // it's here",
    "  /* it's */ a={9}>it's {10}</div>",
  ].join("\n");
  const literals = (await colors("src/A.svelte", text)).map((row) =>
    row.filter((word) => word.endsWith(":literal")),
  );
  assert.deepEqual(
    literals.map((row) => row.join(" ").replaceAll(":literal", "")),
    ["1", "2", "3 4", "5 6", "7 8", "", "9 10"],
  );
});

test("a slash is read by what stands before it", async () => {
  const text = [
    "<li>{#if a}x{/if}</li>{ /each }/{1}",
    "{a / '/}'}{b.map((c) => /}/g.test(c), 3)}",
    "<a href=http://x/{4} b={(a, /[/}]/, 5)}>{6}</a>",
    "{f(<b>http://x</b>, 7)}{8}",
  ].join("\n");
  assert.deepEqual(await colors("src/A.svelte", text), [
    [
      "li:type",
      "#if:keyword",
      "/if:keyword",
      "li:type",
      "/each:keyword",
      "1:literal",
    ],
    [
      "'/}':string",
      "map:function",
      "/}/g:string",
      "test:function",
      "3:literal",
    ],
    [
      "a:type",
      "4:literal",
      "/[/}]/:string",
      "5:literal",
      "6:literal",
      "a:type",
    ],
    ["f:function", "b:type", "b:type", "7:literal", "8:literal"],
  ]);
});

test("closing tags leave the colors of a long component", async () => {
  const line = "<li>{#if done}done{/if}</li> {1}";
  const rows = await colors("src/A.svelte", `${line}\n`.repeat(2000), 1990, 5);
  assert.deepEqual(
    rows.map((row) => row.at(-1)),
    Array.from({ length: 5 }, () => "1:literal"),
  );
});

test("positions count CRLF and characters of several units", async () => {
  const text = [
    "",
    "---",
    "const 이름 = '😀'; // 끝",
    "---",
    "<p>😀 {이름 + 1}</p>",
    "{unclosed",
  ].join("\r\n");
  assert.deepEqual(await colors("src/A.astro", text), [
    [],
    [],
    ["const:keyword", "'😀':string", "// 끝:comment"],
    [],
    ["p:type", "1:literal", "p:type"],
    [],
  ]);
});

// Reading the rest of the text again at each start would take several seconds.
test("a text that never closes is read a few times at most", async () => {
  const size = 100_000;
  for (const text of [
    "<p>{" + "\\'".repeat(size),
    "<p>{" + "'\\\n".repeat(size),
    "<a " + "\\`".repeat(size),
    "<a " + "`".repeat(size + 1),
    "<a " + "{`${".repeat(size),
    "{`${".repeat(size),
    "{".repeat(size),
    "{/*".repeat(size),
    "{//".repeat(size),
    "{" + ",/[".repeat(size),
    '<a b="{'.repeat(size),
  ]) {
    const started = performance.now();
    await new SourceSyntax("a.svelte", text).window(0, 1);
    const taken = performance.now() - started;
    assert.ok(taken < 2000, `${text.slice(0, 12)}: ${Math.round(taken)} ms`);
  }
});

test("a cancelled source gives no colors", async () => {
  for (const path of ["a.ts", "a.svelte"]) {
    const source = new SourceSyntax(path, "<script>let a = 1</script>");
    source.cancel();
    assert.deepEqual(await source.window(0, 1), []);
  }
});

test("other files keep one language", async () => {
  assert.deepEqual(await colors("src/a.ts", "const a = 1;\n---"), [
    ["const:keyword", "1:literal"],
    [],
  ]);
  assert.deepEqual(await colors("notes.txt", "const a = 1;"), [[]]);
});
