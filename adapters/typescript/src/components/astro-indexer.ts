// Loaded in the pinned indexer's process when a project selects an Astro component. It adds the
// format to those that the indexer reads through generated TypeScript.

import * as path from "node:path";
import { ScipSymbol } from "@sourcegraph/scip-typescript/dist/src/ScipSymbol.js";
import {
  componentFormats,
  componentPartName,
  type SourceInfo,
} from "@sourcegraph/scip-typescript/dist/src/Svelte.js";
import ts from "typescript";
import { bundledModules, convert } from "./astro.ts";
import { type Mapping, WrittenText } from "./written-text.ts";

interface Transformed {
  code: string;
  parts: string[];
  mappings: readonly Mapping[];
}

componentFormats.push({
  extension: ".astro",
  ambientFiles: () => [],
  scriptKind: () => ts.ScriptKind.TSX,
  transform(fileName, text): Transformed {
    const tsx = convert(text, path.basename(fileName));
    const parts = bundledModules(text, tsx);
    const imports = parts.map((_, index) => {
      const name = path.basename(componentPartName(fileName, index));
      return `import ${JSON.stringify(`./${name}`)};\n`;
    });
    return { code: tsx.code + imports.join(""), parts, mappings: tsx.mappings };
  },
  sourceInfo: (sourceFile, text, transformed) =>
    new AstroSourceInfo(sourceFile, text, (transformed as Transformed).mappings),
});

class AstroSourceInfo implements SourceInfo {
  readonly language = "Astro";
  readonly isComponent = true;
  readonly fileName: string;
  readonly originalText: string;
  ambiguousMapping = false;
  readonly #sourceFile: ts.SourceFile;
  readonly #written: WrittenText;

  constructor(sourceFile: ts.SourceFile, text: string, mappings: readonly Mapping[]) {
    this.fileName = sourceFile.fileName;
    this.originalText = text;
    this.#sourceFile = sourceFile;
    this.#written = new WrittenText(text, sourceFile.text, mappings);
  }

  range(node: ts.Node): number[] | undefined {
    if (node.getSourceFile() !== this.#sourceFile) return undefined;
    if (ts.isSourceFile(node)) return this.#written.range(0, this.originalText.length);
    const [start, end] = [node.getStart(), node.end];
    if (end <= start) return undefined;
    if (ts.isMemberName(node) || ts.isStringLiteralLike(node)) {
      const at = this.#at(start, end);
      return at === undefined ? undefined : this.#written.range(at, at + end - start);
    }
    const first = this.#at(start, start + 1);
    const last = this.#at(end - 1, end);
    return first === undefined || last === undefined || last < first
      ? undefined
      : this.#written.range(first, last + 1);
  }

  declarationSymbol(
    node: ts.Node,
    symbolForNode: (node: ts.Node) => ScipSymbol,
  ): ScipSymbol | undefined {
    const name = ts.isSourceFile(node) ? undefined : (node as ts.NamedDeclaration).name;
    if (name === undefined || !ts.isIdentifier(name) || this.range(name) !== undefined) {
      return undefined;
    }
    // The generated function is what an import of the component gives. Everything else that
    // the converter declares is not in the component.
    return ts.isFunctionDeclaration(node) ? symbolForNode(this.#sourceFile) : ScipSymbol.empty();
  }

  releaseCaches(): void {}

  #at(start: number, end: number): number | undefined {
    const at = this.#written.at(start, end);
    if (at !== "ambiguous") return at;
    this.ambiguousMapping = true;
    return undefined;
  }
}
