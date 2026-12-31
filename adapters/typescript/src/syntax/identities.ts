import ts from "typescript";
import { nodeRange } from "../ranges.ts";
import { compareRange, type IndexedDocument } from "./positions.ts";

export interface IdentityFact {
  row: "identity";
  anchor: { file: string; line: number; col: number };
  name?: string;
  key_stability: "positional";
}

// A member of a type literal without a name of its own, by the literal's ordinal.
const METHOD_ORDINAL = /\(ordinal\d+\)\.$/;
const PROPERTY_ORDINAL = /[.#]ordinal\d+:(?:[\w$+-]+|`(?:[^`]|``)*`)\.$/;

// The script of an Astro component that a name belongs to.
const SCRIPT = /^script-\d+:(?=.)/;

// Whether a descriptor is that of an object literal's member: the key as written, followed by
// its ordinal in the file.
function countsKey(descriptor: string, written: string): boolean {
  // The file-local counter follows getText() inside the escaped meta descriptor.
  if (!descriptor.endsWith(":")) return false;
  const encoded = descriptor.slice(0, -1);
  const label =
    encoded.startsWith("`") && encoded.endsWith("`")
      ? encoded.slice(1, -1).replaceAll("``", "`")
      : encoded;
  return label.startsWith(written) && /^\d+$/.test(label.slice(written.length));
}

function moduleSymbol(index: IndexedDocument): string | undefined {
  const module = index.definitionAt(0, 0);
  return module !== undefined && compareRange(module.name, [0, 0, 0, 0]) === 0
    ? module.symbol
    : undefined;
}

/** The positional definitions of a component. Its markup defines members of object literals
 * too, so they are read from the index and the written token instead of a syntax tree. */
export function componentIdentityFacts(
  file: string,
  text: string,
  index: IndexedDocument,
): IdentityFact[] {
  const module = moduleSymbol(index);
  if (module === undefined) return [];
  const lines = text.split("\n");
  return index.soleDefinitions().flatMap(({ symbol, name: [line, col, endLine, endCol] }) => {
    if (!symbol.startsWith(module) || line !== endLine) return [];
    const descriptor = symbol.slice(module.length).replace(SCRIPT, "");
    const written = lines[line]?.slice(col, endCol) ?? "";
    if (
      !countsKey(descriptor, written) &&
      !METHOD_ORDINAL.test(descriptor) &&
      !PROPERTY_ORDINAL.test(descriptor)
    )
      return [];
    const row: IdentityFact = {
      row: "identity",
      anchor: { file, line, col },
      key_stability: "positional",
    };
    const plain = /^(["']?)([^\\"'\p{Surrogate}]*)\1$/u.exec(written);
    if (plain?.[2] !== undefined && !/^\d/.test(written)) row.name = plain[2];
    return [row];
  });
}

/** Positional definitions marked by the pinned SCIP indexer. */
export function identityFacts(
  file: string,
  sf: ts.SourceFile,
  index: IndexedDocument,
): IdentityFact[] {
  const module = moduleSymbol(index);
  if (module === undefined) return [];
  const rows: IdentityFact[] = [];
  const visit = (node: ts.Node) => {
    ts.forEachChild(node, visit);
    const objectProperty = ts.isPropertyAssignment(node) || ts.isShorthandPropertyAssignment(node);
    if (!objectProperty && !(ts.isMethodSignature(node) || ts.isPropertySignature(node))) {
      return;
    }
    const token = node.name;
    const range = nodeRange(sf, token);
    const [line, col] = range;
    const definition = index.definitionAt(line, col);
    if (
      definition === undefined ||
      compareRange(definition.name, range) !== 0 ||
      !definition.symbol.startsWith(module)
    ) {
      return;
    }
    const descriptor = definition.symbol.slice(module.length);
    if (objectProperty) {
      if (!countsKey(descriptor, token.getText(sf))) return;
    } else {
      if (!ts.isTypeLiteralNode(node.parent)) return;
      const ordinal = ts.isMethodSignature(node) ? METHOD_ORDINAL : PROPERTY_ORDINAL;
      if (!ordinal.test(descriptor)) return;
    }
    const row: IdentityFact = {
      row: "identity",
      anchor: { file, line, col },
      key_stability: "positional",
    };
    // An escape can write half of a surrogate pair, which is no text for the engine to read.
    if (
      (ts.isIdentifier(token) || ts.isStringLiteral(token)) &&
      !/\p{Surrogate}/u.test(token.text)
    ) {
      row.name = token.text;
    }
    rows.push(row);
  };
  visit(sf);
  return rows;
}
