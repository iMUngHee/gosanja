import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const events = readFileSync(0, "utf8").trim().split("\n").map(JSON.parse);
const artifact = events.find(
  (event) =>
    event.reason === "compiler-artifact" &&
    event.target.name === "wasm_smoke" &&
    event.executable?.endsWith(".wasm"),
);
assert.ok(artifact, "Cargo did not emit the WASM smoke executable");

const module = new WebAssembly.Module(readFileSync(artifact.executable));
const imports = WebAssembly.Module.imports(module);
console.log("wasm imports", JSON.stringify(imports));
assert.deepEqual(
  imports,
  [],
  "The viewer model must run without host imports. To trace a dependency, run " +
    "cargo tree --locked --target wasm32-unknown-unknown -e normal -i <crate> in viewer/.",
);
const instance = new WebAssembly.Instance(module);
const checks = [
  "passed",
  "manifest",
  "tables",
  "model integrity",
  "entity search",
  "matching source digest",
  "mismatching source digest",
  "diff verdict and test filter",
  "diff impact query",
  "diff impact count and coverage",
  "snapshot structure graph",
  "structure arrow evidence and source range",
  "scoped and definition-level dependencies",
];
const result = instance.exports.main(0, 0);
assert.equal(result, 0, "WASM model smoke check: " + checks[result]);
console.log("WASM snapshot, source, diff and structure queries: PASS");
