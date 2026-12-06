import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import { checkCompound } from "./compound-layout.mjs";

const bindings = await import(pathToFileURL(process.argv[2]));
await bindings.default({ module_or_path: await readFile(process.argv[3]) });
checkCompound(bindings);
for (const removed of ["MapScene", "PackedScene", "MapTheme", "palette"])
  assert.equal(removed in bindings, false, removed);
console.log(
  "compound scene bindings: nested geometry, exact hits, pins, camera and retired exports",
);
