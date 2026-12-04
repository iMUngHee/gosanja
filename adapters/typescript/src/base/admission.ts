import * as fs from "node:fs";
import * as path from "node:path";
import { type Document, type SymbolInformation, SymbolRole } from "@scip-code/scip";
import { Packages } from "@sourcegraph/scip-typescript/dist/src/Packages.js";
import type { Skipped } from "../contract.ts";
import { hasControl, inside, wellFormed } from "../paths.ts";
import type { Admitted, Field } from "../scip.ts";
import { readSource } from "../source.ts";

/** The extensions of the documents the adapter publishes. */
export const EXTENSIONS = [".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"];

interface Admission {
  kept: Admitted[];
  dropped: Set<Field>;
  skipped: Skipped[];
}

// admit judges each document. It returns a failure code when the index as a whole cannot be
// published.
export function admit(root: string, fields: Field[]): Admission | string {
  const packages = new Packages(root);
  const kept: Admitted[] = [];
  const dropped = new Set<Field>();
  const skipped: Skipped[] = [];
  const symbols: string[] = [];
  for (const field of fields) {
    if (field.external !== undefined) {
      symbols.push(...informationSymbols(field.external));
      continue;
    }
    const document = field.document;
    if (document === undefined) continue;
    const rel = document.relativePath;
    const abs = path.join(root, rel);
    if (!wellFormed(rel)) return "index-invalid-document";
    if (hasControl(rel)) {
      dropped.add(field);
      skipped.push({ file: rel, code: "path-unsupported" });
      continue;
    }
    // A document that leads out of the root through a link is published for the engine to
    // judge (its document-outside-root gap); the adapter reads nothing of it.
    if (!inside(root, abs)) continue;
    if (!EXTENSIONS.includes(path.extname(rel))) {
      dropped.add(field);
      skipped.push({ file: rel, code: "unsupported-document" });
      continue;
    }
    let bytes: Uint8Array;
    try {
      bytes = fs.readFileSync(abs);
    } catch {
      return "index-invalid-document";
    }
    const source = readSource(bytes);
    if (!source.ok) {
      dropped.add(field);
      skipped.push({ file: rel, code: source.code });
      continue;
    }
    const module = document.occurrences.find(
      (occurrence) =>
        (occurrence.symbolRoles & SymbolRole.Definition) !== 0 &&
        occurrence.range.length === 3 &&
        occurrence.range.every((n) => n === 0) &&
        occurrence.symbol.endsWith("/"),
    );
    if (module !== undefined && module.symbol !== packages.symbol(abs).value) {
      skipped.push({ file: rel, code: "identity-split" });
    }
    kept.push({ rel, abs, text: source.text, document });
    symbols.push(...documentSymbols(document));
  }
  if (symbols.some(hasMachinePath)) return "identity-has-path";
  return { kept, dropped, skipped };
}

function documentSymbols(document: Document): string[] {
  return [
    ...document.occurrences.map((occurrence) => occurrence.symbol),
    ...document.symbols.flatMap(informationSymbols),
  ];
}

function informationSymbols(information: SymbolInformation): string[] {
  return [
    information.symbol,
    ...information.relationships.map((relationship) => relationship.symbol),
  ];
}

/** Whether a global symbol's package or version field names a place on a machine, which a
 * snapshot must not hold: a rooted path, a drive, a file URI or a home-relative path. */
export function hasMachinePath(symbol: string): boolean {
  if (symbol === "" || symbol.startsWith("local ")) return false;
  const fields = symbolHeader(symbol);
  return fields.slice(2, 4).some((field) => /^(?:[/\\]|[A-Za-z]:|file:|~[/\\])/i.test(field));
}

// symbolHeader splits the four space-separated fields of a symbol's header, where a field's own
// space is written twice (the SCIP symbol grammar).
function symbolHeader(symbol: string): string[] {
  const fields: string[] = [];
  let current = "";
  let i = 0;
  while (i < symbol.length && fields.length < 4) {
    const c = symbol.charAt(i);
    if (c === " ") {
      if (symbol[i + 1] === " ") {
        current += " ";
        i += 2;
        continue;
      }
      fields.push(current);
      current = "";
    } else {
      current += c;
    }
    i++;
  }
  return fields;
}
