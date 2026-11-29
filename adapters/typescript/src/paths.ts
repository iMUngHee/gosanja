// Paths as the snapshot writes them: relative to the root, separated by `/`.

import * as fs from "node:fs";
import * as path from "node:path";

// file.schema.json#/$defs/path: no drive prefix, no `.` or `..` segment, no empty segment, no
// backslash. The adapter also refuses control characters, which no tool handles reliably.
const PORTABLE = /^(?![A-Za-z]:\/)(?!\.{1,2}(?:\/|$))[^/\\]+(?:\/(?!\.{1,2}(?:\/|$))[^/\\]+)*$/;
const CONTROL = /[\u0000-\u001f\u007f]/;

/** Whether `rel` is a path the snapshot can hold. */
export function portable(rel: string): boolean {
  return PORTABLE.test(rel) && !CONTROL.test(rel);
}

/** The path of `abs` relative to `root` with `/` separators, or undefined when `abs` is not
 * inside `root` by its spelling. */
export function relative(root: string, abs: string): string | undefined {
  const rel = path.relative(root, abs);
  if (rel === "" || rel.startsWith("..") || path.isAbsolute(rel)) return undefined;
  return rel.split(path.sep).join("/");
}

/** Whether `abs`, with links followed, lies inside the canonical `root`. A path whose real
 * location cannot be resolved (it does not exist) is judged by its nearest existing ancestor. */
export function inside(root: string, abs: string): boolean {
  let probe = abs;
  let rest = "";
  for (;;) {
    try {
      const real = fs.realpathSync(probe);
      return relative(root, path.join(real, rest)) !== undefined;
    } catch {
      const parent = path.dirname(probe);
      if (parent === probe) return false;
      rest = path.join(path.basename(probe), rest);
      probe = parent;
    }
  }
}
