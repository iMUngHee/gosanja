import assert from "node:assert/strict";
import test from "node:test";
import { countBasis } from "../src/i18n/report-copy.ts";

test("a count names its sites, its tests and the roles it is limited to", () => {
  const counts = [
    { sites: "first" },
    { sites: "first", without: "tests" },
    { sites: "all", without: "test-files" },
    { sites: "all", without: "test-files", roles: true },
  ] as const;
  assert.deepEqual(
    counts.map((count) => countBasis(count, "en")),
    [
      "first site per relation · with tests",
      "first site per relation · without tests",
      "all sites · without test files",
      "all sites · without test files · selected roles only",
    ],
  );
  assert.deepEqual(
    counts.map((count) => countBasis(count, "ko")),
    [
      "관계별 첫 위치 · 테스트 포함",
      "관계별 첫 위치 · 테스트 제외",
      "모든 위치 · 테스트 파일 제외",
      "모든 위치 · 테스트 파일 제외 · 고른 역할만",
    ],
  );
});
