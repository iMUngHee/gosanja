import assert from "node:assert/strict";
import test from "node:test";
import {
  backingSize,
  measureCardWidths,
  readPaintedRoutes,
} from "../src/map/compound-painter.ts";

test("compound painters measure captions and round the backing store once", () => {
  assert.deepEqual(backingSize({ width: 400.2, height: 240.7 }, 2), {
    width: 800,
    height: 481,
  });
  const context = {
    font: "",
    measureText(text: string) {
      return { width: text.length * 7 } as TextMetrics;
    },
  };
  assert.deepEqual(
    measureCardWidths(context, ["file"], 1, "monospace", [["directory"]]),
    [75],
  );
});

test("the legend observations follow admitted stroke members and flags", () => {
  assert.deepEqual(
    readPaintedRoutes({
      strokes: new Uint32Array([0, 1, 0, 0, 1, 2, 2, 0]),
      members: new Uint32Array([4, 7, 9, 11]),
    }),
    {
      directions: new Set([4, 7, 9]),
      single: true,
      shared: true,
      feedback: true,
    },
  );
  assert.deepEqual(
    readPaintedRoutes({
      strokes: new Uint32Array(0),
      members: new Uint32Array([3]),
    }),
    { directions: new Set(), single: false, shared: false, feedback: false },
  );
});
