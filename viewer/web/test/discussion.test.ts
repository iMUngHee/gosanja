import assert from "node:assert/strict";
import test from "node:test";
import { discussionFrom } from "../src/app/discussion.ts";

const snapshot = "a".repeat(64);
const entry = {
  title: "Choose",
  note: "Checks for an empty list.",
  file: "src/views.rs",
  line: 4,
};
function hash(steps: unknown[]) {
  return (
    "#discussion=" +
    encodeURIComponent(JSON.stringify({ snapshot, question: "How?", steps }))
  );
}

test("discussion anchors are one-based and belong to one graph", () => {
  assert.deepEqual(discussionFrom(hash([entry]), snapshot), {
    question: "How?",
    steps: [entry],
  });
  assert.equal(discussionFrom(hash([entry]), "b".repeat(64)), "stale");
  assert.equal(discussionFrom(hash([entry])), "stale");
  assert.equal(discussionFrom("#else"), undefined);
});

test("a broken or oversized link never produces a partial discussion", () => {
  for (const invalid of [
    { line: 0 },
    { line: 1.5 },
    { file: "../outside" },
    { file: "/absolute" },
    { file: "a\\b" },
    { title: " " },
    { note: false },
  ])
    assert.equal(
      discussionFrom(hash([entry, { ...entry, ...invalid }]), snapshot),
      "invalid",
    );
  for (const broken of [
    "#discussion=%",
    " #discussion=".trim() + "a".repeat(65536),
    hash([]),
    hash(Array(13).fill(entry)),
  ]) {
    assert.equal(discussionFrom(broken, snapshot), "invalid");
  }
});
