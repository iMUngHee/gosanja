import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import pin from "../indexer/pin.json" with { type: "json" };

export const INDEXER_VERSION = pin.version;

/** A changed file is reported by package-relative path, including when it is missing. */
export function mismatchedIndexerFile(directory: string): string | undefined {
  return Object.entries(pin.files).find(([file, hash]) => {
    try {
      const actual = createHash("sha256")
        .update(readFileSync(join(directory, file)))
        .digest("hex");
      return actual !== hash;
    } catch {
      return true;
    }
  })?.[0];
}
