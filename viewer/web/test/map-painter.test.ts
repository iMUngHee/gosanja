import assert from "node:assert/strict";
import test from "node:test";
import { backingSize, measureCardWidths } from "../src/map/compound-painter.ts";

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
