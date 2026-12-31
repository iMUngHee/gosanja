import * as path from "node:path";
import ts from "typescript";
import type { OutlineNode } from "./outline.ts";
import { nodeRange, type Range } from "../ranges.ts";
import type { IndexedDocument } from "./positions.ts";

export function localTargets(
  sf: ts.SourceFile,
  index: IndexedDocument,
  outlines: readonly (OutlineNode[] | undefined)[],
): void {
  const rows: { names: Range[]; sites: { node: OutlineNode; token: Range }[] }[] = [];
  for (const outline of outlines) {
    if (outline === undefined) continue;
    const names: Range[] = [];
    const sites: { node: OutlineNode; token: Range }[] = [];
    const stack = [...outline];
    for (let node = stack.pop(); node !== undefined; node = stack.pop()) {
      if (node.name !== undefined) names.push(node.name);
      const token = node.callee ?? node.tag;
      if (token !== undefined && index.referencesAt(token).size === 0) sites.push({ node, token });
      for (const child of node.children ?? []) stack.push(child);
    }
    if (names.length > 0 && sites.length > 0) rows.push({ names, sites });
  }
  if (rows.length === 0) return;

  // Ask only this file's compiler service. Its reference entries include writes through
  // destructuring and other assignment forms, even when no SCIP reference survived.
  const file = sf.fileName;
  const text = ts.ScriptSnapshot.fromString(sf.text);
  const service = ts.createLanguageService({
    getCompilationSettings: () => ({
      allowJs: true,
      jsx: ts.JsxEmit.Preserve,
      noLib: true,
      noResolve: true,
      types: [],
    }),
    getScriptFileNames: () => [file],
    getScriptVersion: () => "0",
    getScriptSnapshot: (name) => (name === file ? text : undefined),
    getCurrentDirectory: () => path.dirname(file),
    getDefaultLibFileName: () => "lib.d.ts",
    fileExists: (name) => name === file,
    readFile: (name) => (name === file ? sf.text : undefined),
  });
  try {
    const program = service.getProgram();
    const source = program?.getSourceFile(file);
    if (program === undefined || source === undefined) return;
    const checker = program.getTypeChecker();
    const bindings = new Map<string, ts.Identifier>();
    const uses = new Map<string, ts.Identifier>();
    let dynamicLookup = false;
    const visit = (node: ts.Node): void => {
      if (ts.isWithStatement(node)) dynamicLookup = true;
      if (ts.isCallExpression(node)) {
        let expression: ts.Expression = node.expression;
        while (ts.isParenthesizedExpression(expression)) expression = expression.expression;
        if (ts.isIdentifier(expression) && expression.text === "eval") dynamicLookup = true;
      }
      if (ts.isIdentifier(node)) {
        const parent = node.parent;
        if (
          (ts.isFunctionDeclaration(parent) || ts.isVariableDeclaration(parent)) &&
          parent.name === node
        ) {
          bindings.set(nodeRange(source, node).join(":"), node);
        }
        if (
          (ts.isCallExpression(parent) && parent.expression === node) ||
          (ts.isTaggedTemplateExpression(parent) && parent.tag === node) ||
          ((ts.isJsxOpeningElement(parent) || ts.isJsxSelfClosingElement(parent)) &&
            parent.tagName === node)
        ) {
          uses.set(nodeRange(source, node).join(":"), node);
        }
      }
      ts.forEachChild(node, visit);
    };
    visit(source);
    if (dynamicLookup) return;

    const stable = new Map<ts.Symbol, boolean>();
    for (const { names, sites } of rows) {
      const local = new Map<ts.Symbol, { name: ts.Identifier; range: Range }>();
      for (const range of names) {
        const name = bindings.get(range.join(":"));
        if (name === undefined) continue;
        const symbol = checker.getSymbolAtLocation(name);
        if (symbol?.declarations?.length !== 1) continue;
        if (
          !ts.isExternalModule(source) &&
          ts.findAncestor(name.parent.parent, ts.isFunctionLike) === undefined
        )
          continue;
        local.set(symbol, { name, range });
      }
      for (const { node, token } of sites) {
        const use = uses.get(token.join(":"));
        if (use === undefined) continue;
        const symbol = checker.getSymbolAtLocation(use);
        if (symbol === undefined) continue;
        const target = local.get(symbol);
        if (target === undefined || use.getText(source) !== target.name.getText(source)) continue;
        if (!stable.has(symbol)) {
          const declaration = target.name.getStart(source);
          const references = service.getReferencesAtPosition(file, declaration);
          stable.set(
            symbol,
            references?.every((ref) => !ref.isWriteAccess || ref.textSpan.start === declaration) ===
              true,
          );
        }
        if (stable.get(symbol)) node.target = target.range;
      }
    }
  } finally {
    service.dispose();
  }
}
