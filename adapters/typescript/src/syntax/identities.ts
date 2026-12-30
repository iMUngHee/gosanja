import ts from "typescript";
import { compareRange, type IndexedDocument, nodeRange } from "./positions.ts";

export interface IdentityFact {
  row: "identity";
  anchor: { file: string; line: number; col: number };
  name?: string;
  key_stability: "positional";
}

/** Positional definitions marked by the pinned SCIP indexer. */
export function identityFacts(
  file: string,
  sf: ts.SourceFile,
  index: IndexedDocument,
): IdentityFact[] {
  const module = index.definitionAt(0, 0);
  if (module === undefined || compareRange(module.name, [0, 0, 0, 0]) !== 0) return [];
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
      !definition.symbol.startsWith(module.symbol)
    ) {
      return;
    }
    const descriptor = definition.symbol.slice(module.symbol.length);
    if (objectProperty) {
      // The file-local counter follows getText() inside the escaped meta descriptor.
      if (!descriptor.endsWith(":")) return;
      const encoded = descriptor.slice(0, -1);
      const label =
        encoded.startsWith("`") && encoded.endsWith("`")
          ? encoded.slice(1, -1).replaceAll("``", "`")
          : encoded;
      const written = token.getText(sf);
      if (!label.startsWith(written) || !/^\d+$/.test(label.slice(written.length))) return;
    } else {
      if (!ts.isTypeLiteralNode(node.parent)) return;
      const ordinal = ts.isMethodSignature(node)
        ? /\(ordinal\d+\)\.$/
        : /[.#]ordinal\d+:(?:[\w$+-]+|`(?:[^`]|``)*`)\.$/;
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
