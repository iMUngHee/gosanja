// The adapter contract's types (spec/adapter-contract.md, version 0.7) as this adapter writes
// them. Field order follows the specification, and the tests check every written file against
// spec/schema.

export const CONTRACT = "0.7";

export const BASE = "base";
export const SYNTAX = "syntax";
export const BUILD = "build";

export type LayerName = typeof BASE | typeof SYNTAX | typeof BUILD;

/** The layers the adapter offers, in the contract's order. */
export const OFFERED: readonly LayerName[] = [BASE, SYNTAX, BUILD];

export interface Manifest {
  contract: string;
  name: string;
  version: string;
  languages: string[];
  position_encoding: "utf-16";
  layers: LayerName[];
  requires: { tool: string; version?: string }[];
  markers: string[];
}

export interface Skipped {
  file: string;
  code: string;
}

export interface Entry {
  status: "ok" | "failed";
  diagnostics?: { code: string }[];
  skipped?: Skipped[];
}

export interface Tool {
  name: string;
  version: string;
}

export type Site = [
  file: string,
  startLine: number,
  startCol: number,
  endLine: number,
  endCol: number,
];

export interface Result {
  contract: string;
  layers: Partial<Record<LayerName, Entry>>;
  tools?: Tool[];
  unresolved_modules?: Site[];
}

/** A successful entry with its diagnostics and skips, each sorted and once. */
export function ok(skipped: Skipped[] = [], diagnostics: string[] = []): Entry {
  const entry: Entry = { status: "ok" };
  const codes = [...new Set(diagnostics)].sort();
  if (codes.length > 0) entry.diagnostics = codes.map((code) => ({ code }));
  const files = uniqueSkips(skipped);
  if (files.length > 0) entry.skipped = files;
  return entry;
}

/** A failed entry with one diagnostic code. The adapter writes codes alone, so that a failed
 * result is as repeatable as a successful one. */
export function failed(code: string): Entry {
  return { status: "failed", diagnostics: [{ code }] };
}

function uniqueSkips(skipped: Skipped[]): Skipped[] {
  const seen = new Map<string, Skipped>();
  for (const skip of skipped) seen.set(`${skip.file}\0${skip.code}`, skip);
  return [...seen.values()].sort(
    (a, b) => compareBytes(a.file, b.file) || compareBytes(a.code, b.code),
  );
}

/** Orders two strings by their UTF-8 bytes, the order the specification sorts by. */
export function compareBytes(a: string, b: string): number {
  return Buffer.compare(Buffer.from(a, "utf8"), Buffer.from(b, "utf8"));
}
