// The adapter's pure helpers, each against inputs that tell its cases apart: paths, positions,
// the result entries, build rows and the index stream.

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
  SymbolInformationSchema,
  SymbolRole,
  ToolInfoSchema,
} from "@scip-code/scip";
import { hasMachinePath } from "../src/base.ts";
import { buildLayer, targetKey } from "../src/build.ts";
import { compareBytes, ok } from "../src/contract.ts";
import { hasControl, inside, portable, relative, wellFormed } from "../src/paths.ts";
import { readStream, writeStream } from "../src/scip.ts";
import { invariantBreak, type Row } from "../src/syntax/layer.ts";
import { scipRange } from "../src/ranges.ts";
import { compareRange, IndexedDocument, within } from "../src/syntax/positions.ts";
import { scratch, writeTree } from "./support/world.ts";

test("a path is well formed only when relative, with no dot segment, drive or backslash", () => {
  for (const rel of [
    "a.ts",
    "src/a.ts",
    "..lib/a.ts",
    "a..b/c",
    ".hidden/a.ts",
    "a/.b",
    "a b/c%d",
  ]) {
    assert.equal(wellFormed(rel), true, rel);
    assert.equal(portable(rel), true, rel);
  }
  for (const rel of [
    "",
    ".",
    "..",
    "./a",
    "../a",
    "a/.",
    "a/..",
    "a/./b",
    "a/../b",
    "a//b",
    "/a",
    "a/",
    "C:/a",
    "a\\b",
  ]) {
    assert.equal(wellFormed(rel), false, rel);
    assert.equal(portable(rel), false, rel);
  }
  for (const rel of ["a\tb", "a\u0000b", "a\u001fb", "a\u007fb", "a\nb"]) {
    assert.equal(wellFormed(rel), true, JSON.stringify(rel));
    assert.equal(hasControl(rel), true, JSON.stringify(rel));
    assert.equal(portable(rel), false, JSON.stringify(rel));
  }
  assert.equal(hasControl("a\u0080b"), false, "C1 controls are not refused");
});

test("relative names a path inside the root by its spelling and nothing else", () => {
  const root = path.join(path.sep, "r", "root");
  assert.equal(relative(root, path.join(root, "a", "b.ts")), "a/b.ts");
  assert.equal(relative(root, path.join(root, "..lib", "a.ts")), "..lib/a.ts");
  assert.equal(relative(root, root), undefined);
  assert.equal(relative(root, path.join(root, "..")), undefined);
  assert.equal(relative(root, path.join(root, "..", "x.ts")), undefined);
  assert.equal(relative(root, path.join(path.sep, "r", "rootx", "a.ts")), undefined);
});

test("inside follows links and judges a missing path by its nearest existing ancestor", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "root");
  writeTree(dir, { "root/a.ts": "", "outside/o.ts": "" });
  fs.symlinkSync(path.join(dir, "outside"), path.join(root, "out"));
  assert.equal(inside(root, path.join(root, "a.ts")), true);
  assert.equal(inside(root, path.join(root, "missing", "deeper", "b.ts")), true);
  assert.equal(inside(root, path.join(root, "out", "o.ts")), false);
  assert.equal(inside(root, path.join(root, "out", "missing.ts")), false);
  assert.equal(inside(root, path.join(dir, "outside", "o.ts")), false);
  assert.equal(inside(root, root), false, "the root itself is not inside it");
});

test("a SCIP range of three or four integers is four, and any other length none", () => {
  assert.deepEqual(scipRange([1, 2, 3]), [1, 2, 1, 3]);
  assert.deepEqual(scipRange([1, 2, 3, 4]), [1, 2, 3, 4]);
  assert.equal(scipRange([]), undefined);
  assert.equal(scipRange([1, 2]), undefined);
  assert.equal(scipRange([1, 2, 3, 4, 5]), undefined);
});

test("ranges compare field by field, and one lies within another up to equal ends", () => {
  assert.equal(compareRange([1, 2, 3, 4], [1, 2, 3, 4]), 0);
  for (const [a, b] of [
    [
      [0, 9, 9, 9],
      [1, 0, 0, 0],
    ],
    [
      [1, 0, 9, 9],
      [1, 1, 0, 0],
    ],
    [
      [1, 1, 0, 9],
      [1, 1, 1, 0],
    ],
    [
      [1, 1, 1, 0],
      [1, 1, 1, 1],
    ],
  ] as const) {
    assert.ok(compareRange([...a], [...b]) < 0, `${a} < ${b}`);
    assert.ok(compareRange([...b], [...a]) > 0, `${b} > ${a}`);
  }
  const outer: [number, number, number, number] = [2, 4, 5, 6];
  assert.equal(within([2, 4, 5, 6], outer), true, "equal");
  assert.equal(within([3, 0, 4, 9], outer), true);
  assert.equal(within([2, 3, 5, 6], outer), false, "starts before on the first line");
  assert.equal(within([1, 9, 5, 6], outer), false, "starts on an earlier line");
  assert.equal(within([2, 4, 5, 7], outer), false, "ends after on the last line");
  assert.equal(within([2, 4, 6, 0], outer), false, "ends on a later line");
  assert.equal(within([2, 5, 5, 5], outer), true);
});

test("an indexed document keeps global definitions and references at their exact ranges", () => {
  const occurrence = (symbol: string, range: number[], roles = 0, enclosing: number[] = []) =>
    create(OccurrenceSchema, { symbol, range, symbolRoles: roles, enclosingRange: enclosing });
  const D = SymbolRole.Definition;
  const document = create(DocumentSchema, {
    occurrences: [
      occurrence("p a/f().", [0, 9, 10], D),
      // The same site observed again, this time with an extent: the extent is kept.
      occurrence("p a/f().", [0, 9, 10], D, [0, 0, 2, 1]),
      occurrence("p a/g().", [3, 9, 10], D, [3, 0, 3, 20]),
      occurrence("p a/g().", [3, 9, 10], D),
      occurrence("local 0", [4, 6, 7], D),
      occurrence("", [5, 0, 1], D),
      occurrence("p a/f().", [6, 0, 1]),
      occurrence("p a/h().", [6, 0, 1]),
      occurrence("local 1", [6, 0, 1]),
      occurrence("p a/f().", [7, 2, 3]),
      occurrence("p a/f().", [8, 1]),
      // One symbol at one start with two ends is two sites.
      occurrence("p a/k().", [9, 4, 5], D),
      occurrence("p a/k().", [9, 4, 6], D),
    ],
  });
  const indexed = new IndexedDocument(document);
  assert.deepEqual(indexed.definitionAt(0, 9), {
    symbol: "p a/f().",
    name: [0, 9, 0, 10],
    enclosing: [0, 0, 2, 1],
  });
  assert.deepEqual(indexed.definitionAt(3, 9)?.enclosing, [3, 0, 3, 20]);
  assert.equal(indexed.definitionAt(4, 6), undefined, "a local");
  assert.equal(indexed.definitionAt(5, 0), undefined, "no symbol");
  assert.equal(indexed.definitionAt(0, 10), undefined, "not the start");
  assert.equal(indexed.definitionAt(9, 4), undefined, "two sites at one start");
  assert.deepEqual([...indexed.definedSymbols()].sort(), [
    "p a/f().",
    "p a/g().",
    "p a/k().",
    "p a/k().",
  ]);
  assert.deepEqual([...indexed.referencesAt([6, 0, 6, 1])].sort(), ["p a/f().", "p a/h()."]);
  assert.deepEqual([...indexed.referencesAt([7, 2, 7, 3])], ["p a/f()."]);
  assert.deepEqual([...indexed.referencesAt([7, 2, 7, 4])], [], "only the exact range");
  assert.deepEqual([...indexed.referencesAt([0, 9, 0, 10])], [], "a definition is no reference");
});

test("an ok entry lists each diagnostic and skip once, sorted by their UTF-8 bytes", () => {
  assert.deepEqual(ok(), { status: "ok" });
  assert.deepEqual(ok([], ["b", "a", "b"]), {
    status: "ok",
    diagnostics: [{ code: "a" }, { code: "b" }],
  });
  assert.deepEqual(
    ok([
      { file: "é.ts", code: "x" },
      { file: "z.ts", code: "y" },
      { file: "z.ts", code: "a" },
      { file: "z.ts", code: "y" },
      { file: "Z.ts", code: "y" },
    ]),
    {
      status: "ok",
      skipped: [
        { file: "Z.ts", code: "y" },
        { file: "z.ts", code: "a" },
        { file: "z.ts", code: "y" },
        { file: "é.ts", code: "x" },
      ],
    },
  );
  assert.ok(compareBytes("z", "é") < 0, "é is two bytes above z");
  assert.ok(compareBytes("\uFFFF", "😀") < 0, "UTF-8, not UTF-16 code units");
  assert.equal(compareBytes("a", "a"), 0);
});

test("build rows are targets by key, then files by path, each with its targets sorted", () => {
  const root = path.join(path.sep, "r");
  const projects = [
    { config: "/r/z/tsconfig.json", rel: "z/tsconfig.json", fileNames: ["/r/b.ts", "/r/a.ts"] },
    { config: "/r/tsconfig.json", rel: "tsconfig.json", fileNames: ["/r/b.ts", "/r/../x.ts"] },
  ];
  const documents = ["b.ts", "a.ts", "c.ts"].map((rel) => ({
    rel,
    abs: path.join(root, rel),
    text: "",
    document: create(DocumentSchema, {}),
  }));
  const { entry, rows } = buildLayer(root, projects, documents);
  assert.deepEqual(entry, { status: "ok", skipped: [{ file: "c.ts", code: "target-unknown" }] });
  assert.deepEqual(rows, [
    { row: "target", key: "tsconfig:tsconfig.json", kind: "project", name: "tsconfig.json" },
    { row: "target", key: "tsconfig:z/tsconfig.json", kind: "project", name: "z/tsconfig.json" },
    { row: "file", file: "a.ts", targets: ["tsconfig:z/tsconfig.json"] },
    { row: "file", file: "b.ts", targets: ["tsconfig:tsconfig.json", "tsconfig:z/tsconfig.json"] },
  ]);
  const long = "x" + "d/".repeat(501) + "tsconfig.json";
  assert.equal(Buffer.byteLength(targetKey(long)), 1024 + 1);
  assert.equal(
    buildLayer(root, [{ config: "", rel: long, fileNames: [] }], []).entry.status,
    "failed",
  );
  const exact = "d/".repeat(501) + "tsconfig.json";
  assert.equal(Buffer.byteLength(targetKey(exact)), 1024);
  assert.equal(
    buildLayer(root, [{ config: "", rel: exact, fileNames: [] }], []).entry.status,
    "ok",
  );
  assert.equal(targetKey("ü/tsconfig.json"), "tsconfig:ü/tsconfig.json");
  assert.equal(targetKey("a\u3000b"), "tsconfig:a%E3%80%80b");
});

test("the index stream keeps every field's bytes, unknown ones included, and decodes the known", () => {
  const metadata = toBinary(
    IndexSchema,
    create(IndexSchema, {
      metadata: create(MetadataSchema, {
        toolInfo: create(ToolInfoSchema, { name: "scip-typescript", version: "0.6.2" }),
      }),
    }),
  );
  const document = toBinary(
    IndexSchema,
    create(IndexSchema, { documents: [create(DocumentSchema, { relativePath: "a.ts" })] }),
  );
  const external = toBinary(
    IndexSchema,
    create(IndexSchema, {
      externalSymbols: [create(SymbolInformationSchema, { symbol: "p x/y()." })],
    }),
  );
  // Field 9 as a varint and field 10 as bytes: fields the adapter does not know.
  const unknown = Uint8Array.from([9 << 3, 0x05, (10 << 3) | 2, 0x02, 0x61, 0x62]);
  const data = Buffer.concat([metadata, unknown, document, external]);
  const stream = readStream(data);
  assert.deepEqual(
    stream.fields.map((field) => field.number),
    [1, 9, 10, 2, 3],
  );
  assert.equal(stream.metadata.length, 1);
  assert.equal(stream.metadata[0]!.toolInfo?.version, "0.6.2");
  assert.equal(stream.fields[3]!.document?.relativePath, "a.ts");
  assert.equal(stream.fields[4]!.external?.symbol, "p x/y().");
  assert.equal(stream.fields[1]!.document, undefined);
  assert.equal(stream.fields[2]!.external, undefined);
  assert.deepEqual(Buffer.from(writeStream(stream.fields, () => true)), data);
  assert.deepEqual(
    Buffer.from(writeStream(stream.fields, (field) => field.number !== 2)),
    Buffer.concat([metadata, unknown, external]),
  );
  // A metadata, document or external field written as a varint is kept and not decoded.
  const odd = Uint8Array.from([1 << 3, 0x01, 2 << 3, 0x01, 3 << 3, 0x01]);
  const oddStream = readStream(odd);
  assert.equal(oddStream.metadata.length, 0);
  assert.deepEqual(
    oddStream.fields.map((field) => [field.document, field.external]),
    [
      [undefined, undefined],
      [undefined, undefined],
      [undefined, undefined],
    ],
  );
  assert.throws(() => readStream(Uint8Array.from([(2 << 3) | 2, 0x05, 0x01])));
});

test("a row breaks the contract's range rules where a range ends before it starts, a node leaves its parent, siblings are out of order or a callee leaves its call", () => {
  const row = (body: Row["body"], outline?: Row["outline"]): Row => {
    const made: Row = { anchor: { file: "a.ts", line: 0, col: 0 }, body };
    if (outline !== undefined) made.outline = outline;
    return made;
  };
  const call = (range: Row["body"], callee?: Row["body"]) =>
    callee === undefined ? { k: "call" as const, range } : { k: "call" as const, range, callee };
  assert.equal(invariantBreak(row([0, 0, 0, 0])), undefined, "an empty body");
  assert.equal(
    invariantBreak(
      row(
        [0, 0, 9, 0],
        [
          call([1, 0, 1, 3], [1, 0, 1, 1]),
          call([1, 0, 1, 3]),
          { k: "loop", detail: "for", range: [2, 0, 4, 1], children: [call([3, 2, 3, 5])] },
        ],
      ),
    ),
    undefined,
    "equal siblings, and a child within its parent",
  );
  for (const [name, broken, message] of [
    [
      "a body that ends before it starts",
      row([1, 0, 0, 9]),
      "the body of a row of a.ts ends before it starts",
    ],
    [
      "a body that ends before it starts on its line",
      row([1, 5, 1, 4]),
      "the body of a row of a.ts ends before it starts",
    ],
    [
      "a node that ends before it starts",
      row([0, 0, 9, 0], [call([2, 4, 2, 3])]),
      "a node of a.ts ends before it starts",
    ],
    [
      "a child outside its parent",
      row(
        [0, 0, 9, 0],
        [{ k: "loop", detail: "for", range: [2, 0, 3, 0], children: [call([3, 0, 3, 3])] }],
      ),
      "a node of a.ts lies outside its parent",
    ],
    [
      "siblings out of order",
      row([0, 0, 9, 0], [call([2, 0, 2, 3]), call([1, 0, 1, 3])]),
      "nodes of a.ts are out of order",
    ],
    [
      "a callee outside its call",
      row([0, 0, 9, 0], [call([2, 4, 2, 7], [2, 0, 2, 1])]),
      "a callee of a.ts lies outside its call",
    ],
    [
      "a break deeper down, after a sound sibling",
      row(
        [0, 0, 9, 0],
        [
          call([1, 0, 1, 3]),
          { k: "loop", detail: "for", range: [2, 0, 4, 1], children: [call([3, 5, 3, 2])] },
        ],
      ),
      "a node of a.ts ends before it starts",
    ],
  ] as const) {
    assert.equal(invariantBreak(broken), message, name);
  }
});

test("a symbol names a place on the machine only in its package or version field", () => {
  for (const symbol of [
    "",
    "local 1",
    // A local's text is not split into fields.
    "local a b /x y",
    // The scheme and the manager are not a package or a version.
    "/x npm pkg 1.0.0 `a.ts`/x().",
    "scip-typescript /x pkg 1.0.0 `a.ts`/x().",
    // An escaped space is the field's own: `~ /x` is no home-relative path.
    "scip-typescript npm ~  /x 1.0.0 `a.ts`/x().",
    // The descriptor is not a field.
    "scip-typescript npm pkg 1.0.0 /x/`a.ts`/x().",
  ]) {
    assert.equal(hasMachinePath(symbol), false, symbol);
  }
  for (const symbol of [
    "scip-typescript npm /x 1.0.0 `a.ts`/x().",
    "scip-typescript npm pkg /x `a.ts`/x().",
    "scip-typescript npm a  b C:x `a.ts`/x().",
  ]) {
    assert.equal(hasMachinePath(symbol), true, symbol);
  }
});
