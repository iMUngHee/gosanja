import assert from "node:assert/strict";
import test from "node:test";
import {
  colourAt,
  contrast,
  defaultPalette,
  readPalette,
  writePalette,
} from "../src/theme/palette.ts";
import { themes } from "../src/theme/schemes.ts";

test("shell text meets the declared contrast on each built-in scheme", () => {
  for (const name of themes) {
    const palette = { ...defaultPalette, name };
    const ratio = (
      ink: "fg" | "secondary" | "tertiary",
      surface: "bg" | "bar" | "control" | "pressed",
    ) => contrast(colourAt(palette, ink), colourAt(palette, surface));
    for (const surface of ["bg", "bar"] as const)
      assert(ratio("tertiary", surface) >= 4.5, name + " " + surface);
    for (const surface of ["control", "pressed"] as const)
      assert(ratio("secondary", surface) >= 4.5, name + " " + surface);
    assert(ratio("fg", "bg") >= 4.5, name);
  }
});

test("reports unknown colours, preserves valid overrides and rejects invalid custom input", () => {
  const draft = readPalette(
    '{"version":1,"base":"Tokyo Night","colors":{"bg":"#111111","extra":"#000000","fg":"#111111"}}',
  );
  assert(draft);
  assert.deepEqual(draft.unknown, ["extra"]);
  assert.deepEqual(
    readPalette(writePalette(draft.palette))?.palette,
    draft.palette,
  );
  const palette = { name: "Custom", custom: draft.palette } as const;
  assert.equal(contrast(colourAt(palette, "fg"), colourAt(palette, "bg")), 1);
  assert.equal(
    readPalette('{"version":1,"base":"Tokyo Night","colors":{"fg":"x"}}'),
    undefined,
  );
});
