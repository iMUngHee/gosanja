import assert from "node:assert/strict";
import test from "node:test";
import { alignLines } from "../src/data/compare/source-alignment.ts";

test("aligns substitutions and inserted lines without losing original indexes", () => {
  assert.deepEqual(
    alignLines(
      ["// starts", "old 🙂", "", "ends"],
      ["// starts", "new 🙂", "extra", "", "ends"],
    ),
    {
      kind: "aligned",
      rows: [
        { kind: "same", old: 0, new: 0 },
        { kind: "changed", old: 1, new: 1 },
        { kind: "added", old: null, new: 2 },
        { kind: "same", old: 2, new: 3 },
        { kind: "same", old: 3, new: 4 },
      ],
    },
  );
  assert.deepEqual(alignLines(["code"], []), {
    kind: "aligned",
    rows: [{ kind: "removed", old: 0, new: null }],
  });
});

test("handles repeated lines stably and retains both sequences", () => {
  const old = ["a", "b", "a", "b", "a"];
  const next = ["b", "a", "b", "c", "a"];
  const result = alignLines(old, next);
  assert.equal(result.kind, "aligned");
  if (result.kind !== "aligned") return;
  assert.deepEqual(
    result.rows.flatMap((row) => (row.old === null ? [] : [old[row.old]])),
    old,
  );
  assert.deepEqual(
    result.rows.flatMap((row) => (row.new === null ? [] : [next[row.new]])),
    next,
  );
  for (const row of result.rows)
    if (row.kind === "same") assert.equal(old[row.old], next[row.new]);
});

test("bounds large unrelated files while trimming equal runs before spending the budget", () => {
  const left = Array.from({ length: 3000 }, () => "left");
  const right = Array.from({ length: 3000 }, () => "right");
  assert.deepEqual(alignLines(left, right), { kind: "limit" });
  const aligned = alignLines([...left, "before"], [...left, "after"]);
  assert.equal(aligned.kind, "aligned");
  if (aligned.kind === "aligned") {
    assert.equal(aligned.rows.length, 3001);
    assert.deepEqual(aligned.rows.at(-1), {
      kind: "changed",
      old: 3000,
      new: 3000,
    });
  }
});
