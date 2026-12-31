import assert from "node:assert/strict";
import * as path from "node:path";
import { test } from "node:test";
import { installed, readJsonl, runEngine, scratch, writeTree } from "./support/world.ts";

test("accessor references and impact distinguish reads, writes and updates", (t) => {
  const dir = scratch(t);
  const root = path.join(dir, "project");
  writeTree(root, {
    "package.json": '{"name":"example","version":"1.0.0"}',
    "tsconfig.json": '{"compilerOptions":{"target":"es2022","types":[]},"include":["src"]}',
    "src/meter.ts": `export class Meter {
  #value = 0;
  other = 1;
  get value() { return this.#value; }
  set value(n: number) { this.#value = n; }
}
`,
    "src/use.ts": `import { Meter } from "./meter";
export function read(m: Meter) { return m.value; }
export function write(m: Meter) { m.value = 1; }
export function add(m: Meter) { m.value += 1; }
export function increment(m: Meter) { ++m.value; }
export function fallback(m: Meter) { m.value ||= 1; }
export function readKey(m: Meter) { return m["value"]; }
export function writeKey(m: Meter) { (m["value"]) = 1; }
export function loop(m: Meter) { for (m.value of [1,2]) {} }
export function unpack(m: Meter) { [m.value] = [2]; }
export function index(m: Meter, a: number[]) { a[m.value] = 3; }
export function assign(m: Meter) { m.value = m.value + 1; }
export function extract({value}: Meter) { return value; }
export function rename({value: n}: Meter) { return n; }
export function unrelated({other: value}: Meter) { return value; }
export function update(m: Meter) { m.value! ??= 5; }
export function optional(m?: Meter) { return m?.value; }
export function replace(m: Meter) { ({n: m.value} = {n: 1}); }
`,
  });
  const snapshot = path.join(dir, "snapshot");
  const adapters = installed(t);
  function run(...args: string[]) {
    const result = runEngine(t, args, adapters);
    assert.equal(result.status, 0, result.stderr);
    return result.stdout;
  }
  run("index", "--root", root, "--out", snapshot);
  run("validate", snapshot, "--root", root);
  const rows = readJsonl(path.join(snapshot, "relations.jsonl"));
  for (const [kind, lines] of [
    ["get", [2, 4, 5, 6, 7, 11, 12, 13, 14, 16, 17]],
    ["set", [3, 4, 5, 6, 8, 9, 10, 12, 16, 18]],
  ] as const) {
    const refs = rows.filter((r) => r.rel === "ref" && String(r.to).includes(`<${kind}>value`));
    const sites = refs.flatMap((r) => r.sites as [string, number, number, number, number][]);
    assert.deepEqual(
      sites.map(([, line]) => line + 1).sort((a, b) => a - b),
      lines,
      kind,
    );
    const report = run("impact", snapshot, `Meter.<${kind}>value`);
    assert.match(report, /\badd\s+uses/);
    assert.match(report, kind === "get" ? /\bread\s+uses/ : /\bwrite\s+uses/);
    assert.doesNotMatch(report, kind === "get" ? /\bwrite\s+uses/ : /\bread\s+uses/);
  }
});
