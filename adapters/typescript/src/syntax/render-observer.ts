// Loaded only in the pinned indexer process when syntax is requested.

import { writeFileSync } from "node:fs";
import {
  FileIndexer,
  mergedLocalValue,
  resolvedJsxIntersectionMember,
} from "@sourcegraph/scip-typescript/dist/src/FileIndexer.js";
import { ProjectIndexer } from "@sourcegraph/scip-typescript/dist/src/ProjectIndexer.js";
import ts from "typescript";
import { scipRange, type Range } from "./positions.ts";
import type { RenderSite } from "./renders.ts";

const output = process.env.GOSANJA_RENDER_VALUES;
if (output === undefined) throw new Error("the render observation output path is required");

interface TagVisit {
  file: string;
  range: Range;
  tag: ts.Node;
  symbol: ts.Symbol;
  raw: Map<ts.Declaration, string>;
}

let pending: TagVisit[] = [];
const visit = FileIndexer.prototype.visitSymbolOccurrence;

FileIndexer.prototype.visitSymbolOccurrence = function (node, symbol) {
  const parent = node.parent;
  const tag = ts.isPropertyAccessExpression(parent) && parent.name === node ? parent : node;
  const jsx = tag.parent;
  if (
    !(ts.isJsxOpeningElement(jsx) || ts.isJsxSelfClosingElement(jsx)) ||
    jsx.tagName !== tag ||
    (tag === node && (!ts.isIdentifier(node) || /^[a-z]|-/.test(node.text)))
  ) {
    return visit.call(this, node, symbol);
  }

  // Extra scipSymbol() calls can allocate symbols and change the indexer's numbering.
  const scipSymbol = this.scipSymbol;
  const raw = new Map<ts.Declaration, string>();
  this.scipSymbol = function (declaration) {
    const emitted = scipSymbol.call(this, declaration);
    raw.set(declaration, emitted.value);
    return emitted;
  };
  try {
    visit.call(this, node, symbol);
  } finally {
    Reflect.deleteProperty(this, "scipSymbol");
  }
  const range = scipRange(this.sourceInfo.range(node) ?? []);
  if (range !== undefined && raw.size > 0)
    pending.push({
      file: this.document.relativePath,
      range,
      tag,
      symbol,
      raw,
    });
};

// JSX reads an accessor. The checker can keep its setter as valueDeclaration if it was first.
function readableDeclaration(symbol: ts.Symbol): ts.Declaration | undefined {
  const declaration = symbol.valueDeclaration;
  return declaration !== undefined && ts.isSetAccessorDeclaration(declaration)
    ? symbol.declarations?.find(ts.isGetAccessorDeclaration)
    : declaration;
}

const observations = new Map<string, RenderSite[]>();
let observationFailed = false;
const indexProject = ProjectIndexer.prototype.index;

ProjectIndexer.prototype.index = function () {
  const visits = pending;
  try {
    indexProject.call(this);
  } finally {
    pending = [];
  }
  if (observationFailed) return;

  // The project's documents are already written. Its checker and SCIP symbol cache
  // are project-local even when parsed source files are shared between projects.
  const checker = this.checker;
  try {
    tags: for (const { file, range, tag, symbol, raw } of visits) {
      let part = tag;
      for (;;) {
        const segment = ts.isPropertyAccessExpression(part) ? part.name : part;
        const alias = checker.getSymbolAtLocation(segment);
        if (
          alias !== undefined &&
          checker.getTypeOnlyAliasDeclaration(alias) !== undefined &&
          mergedLocalValue(checker, segment) === undefined
        )
          continue tags;
        if (!ts.isPropertyAccessExpression(part)) break;
        part = part.expression;
      }

      // The indexer hands over the import's type for a local value merged with it.
      const local = mergedLocalValue(checker, tag);
      const isAlias = local === undefined && (symbol.flags & ts.SymbolFlags.Alias) !== 0;
      const value = local ?? (isAlias ? checker.getAliasedSymbol(symbol) : symbol);
      if ((value.flags & ts.SymbolFlags.Value) === 0) continue;

      const member = resolvedJsxIntersectionMember(
        checker,
        ts.isPropertyAccessExpression(tag) ? tag.name : tag,
        value.declarations ?? [],
      );
      if (member === null) continue;
      const declaration = readableDeclaration(value);
      const selected =
        member !== undefined
          ? [member]
          : isAlias
            ? symbol.declarations
            : declaration === undefined
              ? value.declarations?.filter((declaration) => {
                  // A union or intersection property can have several constituent value declarations.
                  const name = ts.getNameOfDeclaration(declaration);
                  const member = name === undefined ? undefined : checker.getSymbolAtLocation(name);
                  return member !== undefined && readableDeclaration(member) === declaration;
                })
              : [declaration];
      for (const declaration of selected ?? []) {
        const symbol = raw.get(declaration);
        if (symbol === undefined) continue;
        const sites = observations.get(file) ?? [];
        sites.push({ range, symbol });
        observations.set(file, sites);
      }
    }
  } catch (error) {
    observationFailed = true;
    console.error(`gosanja-adapter-typescript: render value observation failed: ${String(error)}`);
  }
};

process.once("exit", () => {
  if (observationFailed) return;
  try {
    writeFileSync(output, JSON.stringify([...observations]));
  } catch (error) {
    console.error(`gosanja-adapter-typescript: render value output failed: ${String(error)}`);
  }
});
