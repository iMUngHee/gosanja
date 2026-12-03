import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";

const [entry, fixture] = process.argv.slice(2);
const { initSync, admission, Session } = await import(pathToFileURL(entry));
initSync({ module: await readFile(join(dirname(entry), "gosanja_web_bg.wasm")) });
const limits = admission();
assert.equal(limits.files.length, 8);
assert.equal(limits.snapshot_bytes, 256 * 1024 * 1024);
assert.equal(limits.table_bytes, 128 * 1024 * 1024);
assert.equal(limits.records, 2_000_000);
const session = new Session();
try {
  for (const [index, name] of limits.files.entries()) {
    const bytes = await readFile(join(fixture, name));
    if (index === 0) session.begin(bytes);
    else session.read_table(name, bytes);
  }
  session.finish();
  const page = session.query({ route: { kind: "overview" }, offset: 0, hide_tests: false });
  assert(page.facts.find(({ label }) => label === "Entities"));
  const request = { route: { kind: "search", text: "" }, offset: 0, hide_tests: false };
  assert.equal(session.query(request).total, 0);
  assert.throws(() => session.query({ ...request, route: { kind: "unrecognized" } }), { kind: "request" });
} finally {
  session.free();
}
console.log("viewer: generated browser bindings open a snapshot and return typed data/errors");
