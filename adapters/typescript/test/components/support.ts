// What the component tests read from an index: every occurrence with the text it covers.

import * as fs from "node:fs";
import * as path from "node:path";
import { SymbolRole } from "@scip-code/scip";
import { readStream } from "../../src/scip.ts";

export interface Occurrence {
  /** `line:column`, from 0, in UTF-16 code units. */
  at: string;
  text: string;
  defines: boolean;
  /** Without the scheme, the manager and the package. A local symbol is `local`. */
  symbol: string;
  package: string;
}

/** The occurrences of one document in source order, without the one of the file itself. */
export function occurrences(root: string, out: string, file: string): Occurrence[] {
  const document = readStream(fs.readFileSync(path.join(out, "index.scip"))).fields.find(
    (field) => field.document?.relativePath === file,
  )?.document;
  if (document === undefined) throw new Error(`the index has no ${file}`);
  const lines = fs.readFileSync(path.join(root, file), "utf8").split("\n");
  return document.occurrences
    .filter(({ range }) => range.join() !== "0,0,0")
    .sort((a, b) => a.range[0]! - b.range[0]! || a.range[1]! - b.range[1]!)
    .map(({ range, symbol, symbolRoles }) => {
      if (range.length !== 3) throw new Error(`${file} has an occurrence over several lines`);
      const [line, start, end] = range as [number, number, number];
      const [, , name, version, ...descriptor] = symbol.split(" ");
      const local = symbol.startsWith("local ");
      return {
        at: `${line}:${start}`,
        text: lines[line]!.slice(start, end),
        defines: (symbolRoles & SymbolRole.Definition) !== 0,
        symbol: local ? "local" : descriptor.join(" "),
        package: local ? "" : `${name} ${version}`,
      };
    });
}

/** `at text symbol` of the global definitions, or of the references. */
export function sites(found: Occurrence[], defines: boolean): string[] {
  return found
    .filter((occurrence) => occurrence.defines === defines && occurrence.symbol !== "local")
    .map(({ at, text, symbol }) => `${at} ${text} ${symbol}`);
}
