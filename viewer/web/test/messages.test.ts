import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync, readdirSync } from "node:fs";
import { parsers } from "prettier/plugins/typescript";
import { localeFrom, preferredLocale } from "../src/i18n/locale.ts";
import { catalogs } from "../src/i18n/messages.ts";
import { displayLabels, displays } from "../src/i18n/display-text.ts";

test("chooses the first supported browser language or falls back to English", () => {
  assert.equal(preferredLocale(["fr-CA", "ko-KR", "en"]), "ko");
  assert.equal(preferredLocale(["en-GB", "ko"]), "en");
  assert.equal(preferredLocale(["KO-kr"]), "ko");
  assert.equal(preferredLocale(["ja-JP"]), "en");
  assert.equal(preferredLocale([]), "en");
});

test("URL preferences accept only canonical explicit language values", () => {
  assert.equal(localeFrom("ko"), "ko");
  assert.equal(localeFrom("en"), "en");
  assert.equal(localeFrom("ko-KR"), undefined);
  assert.equal(localeFrom(null), undefined);
});

test("both catalogs cover the same keys, with locale-specific count grammar", () => {
  const shape = (value: object): unknown =>
    Object.entries(value)
      .sort(([left], [right]) => left.localeCompare(right))
      .map(([key, entry]) => [
        key,
        entry !== null && typeof entry === "object"
          ? shape(entry)
          : typeof entry,
      ]);
  assert.deepEqual(shape(catalogs.ko), shape(catalogs.en));
  assert.equal(catalogs.en.messages.siteCount(1), "1 site");
  assert.equal(catalogs.en.messages.siteCount(1234), "1,234 sites");
  assert.equal(catalogs.ko.messages.siteCount(1), "지점 1곳");
  assert.equal(catalogs.ko.messages.siteCount(1234), "지점 1,234곳");
  assert.equal(catalogs.en.messages.directoryPaths(8, 0), "8 recorded paths");
  assert.equal(catalogs.ko.messages.directoryPaths(8, 0), "기록된 경로 8개");
  assert.equal(
    catalogs.ko.messages.directoryPaths(8, 1),
    "기록된 경로 8개 · 1개 숨김",
  );
  assert.equal(
    catalogs.ko.messages.referenceCount("9007199254740993"),
    "참조 9,007,199,254,740,993건",
  );
});

test("displays typed counts, gap explanations and raw evidence in either language", () => {
  for (const locale of ["en", "ko"] as const) {
    const { text, gapDescription } = displays[locale];
    assert.equal(
      text("src/Incoming relationships.rs"),
      "src/Incoming relationships.rs",
    );
    assert.equal(
      text({ id: "number", decimal: "9007199254740993" }),
      "9,007,199,254,740,993",
    );
    assert.equal(
      text({ id: "directorySummary", files: 1, definitions: 2, gaps: 0 }),
      locale === "en"
        ? "1 file · 2 definitions · 0 gaps"
        : "파일 1개 · 정의 2개 · 근거 공백 0건",
    );
    const note = text({
      id: "gapNote",
      code: "symbol-collision",
      path: "src/lib.rs",
    });
    assert.equal(
      note,
      `symbol-collision · src/lib.rs · ${gapDescription("symbol-collision")}`,
    );
    assert.equal(/[가-힣]/.test(note), locale === "ko");
  }
});

test("line labels leave four-digit source coordinates ungrouped", () => {
  for (const { messages } of Object.values(catalogs)) {
    for (const format of [
      messages.lineNumber,
      messages.matchLine,
      messages.errorLine,
    ]) {
      assert.match(format(1234), /1234/);
    }
  }
  assert.equal(catalogs.ko.messages.filesHidden(1234), "파일 1,234개 숨김");
});

test("each static Korean message and display label contains Hangul", () => {
  const untranslated = { typicalSnapshotUrl: "https://host.example/snapshot/" };
  assert.equal(
    catalogs.ko.messages.typicalSnapshotUrl,
    untranslated.typicalSnapshotUrl,
  );
  const assertKorean = (table: object, prefix = "") => {
    for (const [key, value] of Object.entries(table)) {
      const name = prefix + key;
      if (typeof value === "string" && !Object.hasOwn(untranslated, name)) {
        assert.match(value, /\p{Script=Hangul}/u, name);
      } else if (value !== null && typeof value === "object") {
        assertKorean(value, name + ".");
      }
    }
  };

  assertKorean(catalogs.ko.messages);
  for (const [table, labels] of Object.entries(displayLabels)) {
    for (const [key, [, ...korean]] of Object.entries(labels)) {
      for (const part of korean) {
        assert.match(part, /\p{Script=Hangul}/u, table + "." + key);
      }
    }
  }
});

test("JSX labels use message tables except for the brand and language names", async () => {
  const permittedLiterals = new Set([
    "app/shell.tsx:Gosanja",
    "app/app.tsx:English",
    "app/app.tsx:한국어",
    "app/shell.tsx:Ctrl K",
    "app/shell.tsx:Ctrl B",
    "app/shell.tsx:Ctrl J",
    "app/shell.tsx:Ctrl ,",
    "panels/command.tsx:Enter",
    "panels/command.tsx:Esc",
    "panels/settings.tsx:한국어",
    "panels/settings.tsx:English",
  ]);
  const labelAttributes = new Set([
    "aria-label",
    "aria-description",
    "aria-placeholder",
    "aria-roledescription",
    "alt",
    "placeholder",
    "title",
  ]);
  const directory = new URL("../src/", import.meta.url);
  for (const file of readdirSync(directory, { recursive: true })) {
    if (!file.endsWith(".tsx")) continue;
    const source = readFileSync(new URL(file, directory), "utf8");
    const tree = await parsers.typescript.parse(source, { filepath: file });
    const assertLabel = (text: unknown) => {
      if (typeof text !== "string") return;
      const value = text.trim();
      if (/\p{L}/u.test(value)) {
        assert(permittedLiterals.has(file + ":" + value), file + ": " + value);
      }
    };
    const visit = (node: unknown, inLabel = false) => {
      if (node === null || typeof node !== "object") return;
      if (Array.isArray(node)) {
        for (const child of node) visit(child, inLabel);
        return;
      }
      const item = node as Record<string, unknown>;
      if (item.type === "JSXAttribute") {
        const name = item.name as { name: string };
        if (labelAttributes.has(name.name)) visit(item.value, true);
        return;
      }
      if (item.type === "JSXText" || (inLabel && item.type === "Literal")) {
        assertLabel(item.value);
        return;
      }
      if (item.type === "JSXExpressionContainer") {
        visit(item.expression, true);
        return;
      }
      if (inLabel && item.type === "ConditionalExpression") {
        visit(item.test);
        visit(item.consequent, true);
        visit(item.alternate, true);
        return;
      }
      if (inLabel && item.type === "LogicalExpression") {
        visit(item.left, item.operator !== "&&");
        visit(item.right, true);
        return;
      }
      if (inLabel && item.type === "TemplateLiteral") {
        const quasis = item.quasis as { value: { cooked: string | null } }[];
        for (const part of quasis) assertLabel(part.value.cooked);
        visit(item.expressions, true);
        return;
      }
      for (const child of Object.values(item)) visit(child);
    };
    visit(tree);
  }
});
