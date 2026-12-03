// Fixture setup used by both the gate and the live tests.

import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import type { TestContext } from "node:test";

export const PACKAGE = path.resolve(import.meta.dirname, "../..");
export const REPO = path.resolve(PACKAGE, "../..");
export const FIXTURES = path.join(REPO, "fixtures");

/** A new empty directory, removed when the test ends. Its path has no link in it, so that a
 * comparison of paths the adapter canonicalised holds. */
export function scratch(t: TestContext, prefix = "gosanja-ts-"): string {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), prefix)));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  return dir;
}

/** Copies a fixture's project, without its index and snapshot, to `dest`, writable. */
export function copyFixture(name: string, dest: string): void {
  const from = path.join(FIXTURES, name);
  fs.cpSync(from, dest, {
    recursive: true,
    filter: (src) => {
      const rel = path.relative(from, src);
      return rel !== "index.scip" && rel !== "expected" && !rel.startsWith(`expected${path.sep}`);
    },
  });
  // The copy keeps a read-only checkout's modes, the copied root's own included.
  fs.chmodSync(dest, 0o755);
  for (const entry of fs.readdirSync(dest, { recursive: true, withFileTypes: true })) {
    const target = path.join(entry.parentPath, entry.name);
    fs.chmodSync(target, entry.isDirectory() ? 0o755 : 0o644);
  }
}
