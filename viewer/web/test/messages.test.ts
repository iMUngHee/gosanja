import assert from "node:assert/strict";
import test from "node:test";
import { localeFrom, preferredLocale } from "../src/locale.ts";
import { catalogs } from "../src/messages.ts";
import { displays } from "../src/display-text.ts";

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
