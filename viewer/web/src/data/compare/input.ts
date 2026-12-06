import type { Admission } from "../../../bindings/gosanja_web.js";
import { readSnapshot, type Input } from "../input.ts";
import type { BundleDigests, BundleRole } from "./commit-evidence.ts";

export type ComparisonInput = Record<BundleRole, Input>;
export type ComparisonFile = { file: File; address?: string } | { url: string };

export type ComparisonProgress = {
  role: BundleRole;
  file: string;
  index: number;
  count: number;
  bytes: number;
  download?: true;
  total?: number;
};

export async function comparisonHash(bytes: Uint8Array) {
  const view =
    bytes.buffer instanceof ArrayBuffer
      ? new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength)
      : Uint8Array.from(bytes);
  const digest = await crypto.subtle.digest("SHA-256", view);
  return Array.from(new Uint8Array(digest), (byte) =>
    byte.toString(16).padStart(2, "0"),
  ).join("");
}

// The model consumes each table before its input buffer can be released. Hash
// those same bytes, including empty tables, rather than their parsed contents.
export async function readComparison(
  input: ComparisonInput,
  snapshot: Admission,
  diffFiles: string[],
  ingest: (role: BundleRole, file: string, bytes: Uint8Array) => void,
  progress: (state: ComparisonProgress) => void,
): Promise<{ digests: BundleDigests; bytes: number }> {
  const digests: BundleDigests = { old: [], new: [], diff: [] };
  const count = snapshot.files.length * 2 + diffFiles.length;
  let completedFiles = 0;
  let completedBytes = 0;
  for (const role of ["old", "new", "diff"] as const) {
    const admission =
      role === "diff" ? { ...snapshot, files: diffFiles } : snapshot;
    const hashes: Promise<[string, string]>[] = [];
    const bytes = await readSnapshot(
      input[role],
      admission,
      (file, table) => {
        ingest(role, file, table);
        hashes.push(comparisonHash(table).then((digest) => [file, digest]));
      },
      (file, index, _count, bytes) =>
        progress({
          role,
          file,
          index: completedFiles + index,
          count,
          bytes: completedBytes + bytes,
        }),
    );
    digests[role] = await Promise.all(hashes);
    completedBytes += bytes;
    completedFiles += admission.files.length;
  }
  return { digests, bytes: completedBytes };
}
