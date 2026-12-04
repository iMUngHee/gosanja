import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";

const [entry, fixture] = process.argv.slice(2);
const { initSync, admission, CompareSession } = await import(pathToFileURL(entry));
initSync({ module: await readFile(join(dirname(entry), "gosanja_web_bg.wasm")) });
const compare = new CompareSession();
try {
  const overview = { route: { kind: "overview" } };
  assert.throws(() => compare.query(overview), { kind: "comparison" });
  assert.throws(() => compare.read("old", "files.jsonl", new Uint8Array()), { kind: "comparison" });
  for (const [role, folder] of [
    ["old", join(fixture, "old", "expected")],
    ["new", join(fixture, "new", "expected")],
    ["diff", join(fixture, "expected")],
  ]) {
    const files = role === "diff" ? CompareSession.diff_files() : admission().files;
    for (const name of files) compare.read(role, name, await readFile(join(folder, name)));
  }
  compare.finish();
  const view = compare.query(overview);
  assert.equal(view.kind, "overview");
  assert.deepEqual(view.overview.selected, { added: 12, removed: 7, changed: 4, rekeyed: 2 });
  assert.throws(() => compare.query({ route: { kind: "sites", side: "old", from: 2 ** 32 - 1, to: 0 } }), { kind: "request" });
  assert.equal(compare.has_file("old", "src/lib.rs"), true);
  const source = await readFile(join(fixture, "old", "src", "lib.rs"));
  assert.ok(compare.verify_source("old", "src/lib.rs", source, {}).recorded_lines > 0);
  source[0] ^= 1;
  assert.throws(() => compare.verify_source("old", "src/lib.rs", source, {}), {
    kind: "source",
    message: { id: "sourceDigestMismatch" },
  });
} finally {
  compare.free();
}
console.log("viewer: comparison bindings admit all three bundles and verify a side's source");
