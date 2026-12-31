// Observe the pinned indexer's own Program in the child, including for base-only runs.

import { writeFileSync } from "node:fs";
import * as path from "node:path";
import { ProjectIndexer } from "@sourcegraph/scip-typescript/dist/src/ProjectIndexer.js";
import ts from "typescript";
import type { Site } from "./contract.ts";
import { nodeRange, type Range, scipRange } from "./ranges.ts";

const output = process.env.GOSANJA_UNRESOLVED_MODULES;
if (output === undefined) throw new Error("the module observation output path is required");

const sites: Site[] = [];
let observationFailed = false;
const indexProject = ProjectIndexer.prototype.index;

// TypeScript omits some empty written specifiers from SourceFile.imports.
function emptyModuleSpecifiers(source: ts.SourceFile): ts.StringLiteralLike[] {
  const specifiers: ts.StringLiteralLike[] = [];
  const visit = (node: ts.Node): void => {
    let literal: ts.Node | undefined;
    if (ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) {
      literal = node.moduleSpecifier;
    } else if (ts.isExternalModuleReference(node)) {
      literal = node.expression;
    } else if (ts.isImportTypeNode(node) && ts.isLiteralTypeNode(node.argument)) {
      literal = node.argument.literal;
    } else if (
      ts.isCallExpression(node) &&
      (node.expression.kind === ts.SyntaxKind.ImportKeyword ||
        (ts.isIdentifier(node.expression) && node.expression.text === "require"))
    ) {
      literal = node.arguments[0];
    }
    if (literal !== undefined && ts.isStringLiteralLike(literal) && literal.text === "") {
      specifiers.push(literal);
    }
    ts.forEachChild(node, visit);
  };
  visit(source);
  return specifiers;
}

// Where a file, and each further module that a component holds, names a module that does not
// resolve.
function unresolvedSpecifiers(project: ProjectIndexer, file: string): Range[] {
  const { checker, program, sourceInfos } = project;
  const source = program.getSourceFile(file);
  if (source === undefined) return [];
  const info = sourceInfos.get(source);
  const ranges: Range[] = [];
  const starts = new Set<number>();
  for (const specifier of [...source.imports, ...emptyModuleSpecifiers(source)]) {
    if (specifier.pos < 0) continue;
    const { parent } = specifier;
    if (
      ts.isCallExpression(parent) &&
      ts.isIdentifier(parent.expression) &&
      parent.expression.text === "require" &&
      checker
        .getSymbolAtLocation(parent.expression)
        ?.declarations?.some((decl) => decl.getSourceFile() === source)
    )
      continue;
    // The cache has physical resolutions and their exact import/require modes. The
    // checker also knows ambient modules, including wildcard declarations.
    const ambient = checker.getSymbolAtLocation(specifier);
    if (
      specifier.text !== "" &&
      (program.getResolvedModuleFromModuleSpecifier(specifier, source)?.resolvedModule !==
        undefined ||
        (ambient !== undefined &&
          // A project without its dependencies has none of the framework's modules. The
          // copy beside the transformer declares them for component types alone.
          !ambient.declarations?.every(
            (declaration) => sourceInfos.get(declaration.getSourceFile())?.isOwnFramework === true,
          )))
    )
      continue;
    const start = specifier.getStart(source);
    if (starts.has(start)) continue;
    starts.add(start);
    // An import that a transformer generated has no written range.
    const range =
      info === undefined ? nodeRange(source, specifier) : scipRange(info.range(specifier) ?? []);
    if (range !== undefined) ranges.push(range);
  }
  return [...ranges, ...(info?.parts ?? []).flatMap((part) => unresolvedSpecifiers(project, part))];
}

ProjectIndexer.prototype.index = function () {
  const files = this.config.fileNames.filter((file) => !this.indexedFiles.has(file));
  indexProject.call(this);
  if (observationFailed) return;

  try {
    for (const file of files) {
      if (!this.indexedFiles.has(file)) continue;
      const rel = path.relative(this.options.cwd, file);
      for (const range of unresolvedSpecifiers(this, file)) sites.push([rel, ...range]);
    }
  } catch (error) {
    observationFailed = true;
    console.error(
      `gosanja-adapter-typescript: module resolution observation failed: ${String(error)}`,
    );
  }
};

process.once("exit", () => {
  if (observationFailed) return;
  try {
    writeFileSync(output, JSON.stringify(sites));
  } catch (error) {
    console.error(`gosanja-adapter-typescript: module resolution output failed: ${String(error)}`);
  }
});
