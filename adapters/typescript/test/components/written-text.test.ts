import assert from "node:assert/strict";
import { test } from "node:test";
import { type Mapping, WrittenText } from "../../src/components/written-text.ts";

test("a generated range is placed only where the component has the same text", () => {
  const parts: Mapping[] = [
    [0, 4, 10, 4, 0],
    [4, 2, 14, 2, 0],
    // A replaced part, and one of another length.
    [6, 2, 16, 2, 1],
    [8, 2, 18, 1, 0],
  ];
  const text = "0123456789abXdefghij";
  const written = new WrittenText(text, "abcdefghij", parts);
  assert.equal(written.at(0, 2), 10);
  assert.equal(written.at(4, 6), 14);
  assert.equal(written.at(1, 4), undefined, "the texts differ");
  assert.equal(written.at(3, 5), undefined, "two parts");
  assert.equal(written.at(6, 8), undefined);
  assert.equal(written.at(8, 9), undefined);
  const twice = new WrittenText("aa", "a", [
    [0, 1, 0, 1, 0],
    [0, 1, 1, 1, 0],
  ]);
  assert.equal(twice.at(0, 1), "ambiguous");
});
