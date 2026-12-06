import assert from "node:assert/strict";
import test from "node:test";
import { placePeerCue } from "../src/map/definition-card.ts";

test("edge cues leave room for the visible count badges and cards", () => {
  const viewport = { width: 450, height: 492 };
  const directionCount = { left: 407, top: 369, width: 16, height: 16 };
  const card = { left: 380, top: 388, width: 94, height: 39 };
  const cue = placePeerCue(1, 44, viewport, [directionCount, card]);
  assert.ok(cue);
  assert.equal(cue.left + cue.width, viewport.width - 8);
  assert.ok(cue.top + cue.height + 3 <= directionCount.top);
  assert.equal(
    placePeerCue(1, 44, viewport, [
      { left: 392, top: 0, width: 58, height: viewport.height },
    ]),
    undefined,
  );
});
