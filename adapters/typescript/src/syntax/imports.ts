// Written import and re-export names that have an exact reference in the base index.

import ts from "typescript";
import { nodeRange, type Range } from "../ranges.ts";
import { compareRange, type IndexedDocument } from "./positions.ts";

export function importSites(
  sf: ts.SourceFile,
  index: IndexedDocument,
  program: ts.Program,
): Range[] {
  const sites: Range[] = [];
  const add = (name: ts.ModuleExportName | undefined): void => {
    if (name === undefined) return;
    const range = nodeRange(sf, name);
    if (range[0] === range[2] && index.referencesAt(range).size > 0) sites.push(range);
  };

  const javascript = (sf.flags & ts.NodeFlags.JavaScriptFile) !== 0;
  const visit = (node: ts.Node): void => {
    if (ts.isImportClause(node)) {
      add(node.name);
    } else if (ts.isNamespaceImport(node) || ts.isNamespaceExport(node)) {
      add(node.name);
    } else if (
      ts.isImportSpecifier(node) ||
      (ts.isExportSpecifier(node) && node.parent.parent.moduleSpecifier !== undefined)
    ) {
      add(node.propertyName);
      add(node.name);
    } else if (
      ts.isImportEqualsDeclaration(node) &&
      ts.isExternalModuleReference(node.moduleReference)
    ) {
      add(node.name);
    } else if (
      javascript &&
      ts.isVariableDeclaration(node) &&
      ts.isObjectBindingPattern(node.name)
    ) {
      const call = node.initializer;
      if (
        call !== undefined &&
        ts.isCallExpression(call) &&
        call.questionDotToken === undefined &&
        ts.isIdentifier(call.expression) &&
        call.expression.text === "require" &&
        call.arguments.length === 1 &&
        ts.isStringLiteralLike(call.arguments[0]!) &&
        // TypeScript's synthetic CommonJS require symbol has no declaration.
        program.getTypeChecker().getSymbolAtLocation(call.expression)?.declarations === undefined
      ) {
        for (const element of node.name.elements) {
          if (element.dotDotDotToken !== undefined) continue;
          const name = element.propertyName ?? element.name;
          if (ts.isIdentifier(name) || ts.isStringLiteral(name)) add(name);
        }
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(sf);
  return sites.sort(compareRange);
}
