// Paths as the snapshot writes them: relative to the root, separated by `/`.

import * as fs from "node:fs";
import * as path from "node:path";
import { compareBytes } from "./contract.ts";

// file.schema.json#/$defs/path: no drive prefix, no `.` or `..` segment, no empty segment, no
// backslash. The adapter also refuses control characters, which no tool handles reliably.
const RELATIVE = /^(?![A-Za-z]:\/)(?!\.{1,2}(?:\/|$))[^/\\]+(?:\/(?!\.{1,2}(?:\/|$))[^/\\]+)*$/;
const CONTROL = /[\u0000-\u001f\u007f]/;

/** Whether `rel` is spelled as a path relative to the root, control characters aside. */
export function wellFormed(rel: string): boolean {
  return RELATIVE.test(rel);
}

/** Whether `rel` has a control character. */
export function hasControl(rel: string): boolean {
  return CONTROL.test(rel);
}

/** Whether `rel` is a path the snapshot can hold. */
export function portable(rel: string): boolean {
  return wellFormed(rel) && !hasControl(rel);
}

/** The path of `abs` relative to `root` with `/` separators, or undefined when `abs` is not
 * inside `root` by its spelling. */
export function relative(root: string, abs: string): string | undefined {
  const rel = path.relative(root, abs);
  // A first segment of `..` leaves the root; one such as `..lib` names a directory inside it.
  if (rel === "" || rel === ".." || rel.startsWith(`..${path.sep}`) || path.isAbsolute(rel)) {
    return undefined;
  }
  return rel.split(path.sep).join("/");
}

/** Prefer a selected physical path to its aliases, otherwise the first spelling by UTF-8 bytes. */
export function representative(real: string, candidate: string, previous?: string): string {
  if (previous === undefined || candidate === real) return candidate;
  if (previous === real || compareBytes(previous, candidate) <= 0) return previous;
  return candidate;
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
