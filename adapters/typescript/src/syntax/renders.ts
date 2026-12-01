// JSX component name tokens corroborated by the base index.

import ts from "typescript";
import { compareRange, type IndexedDocument, nodeRange, type Range } from "./positions.ts";

export function renderSites(sf: ts.SourceFile, index: IndexedDocument): Range[] {
  const sites: Range[] = [];
  const visit = (node: ts.Node): void => {
    if (ts.isJsxOpeningElement(node) || ts.isJsxSelfClosingElement(node)) {
      const tag = node.tagName;
      const name = ts.isPropertyAccessExpression(tag)
        ? tag.name
        : ts.isIdentifier(tag) && !/^[a-z]|-/.test(tag.text)
          ? tag
          : undefined;
      if (name !== undefined) {
        const range = nodeRange(sf, name);
        if (index.referencesAt(range).size > 0) sites.push(range);
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(sf);
  return sites.sort(compareRange);
}
