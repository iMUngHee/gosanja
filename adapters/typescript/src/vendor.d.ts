// scip-typescript publishes no type declarations. These describe the interfaces used from
// Packages.js, FileIndexer.js and ProjectIndexer.js in the pinned 0.6.2.
declare module "@sourcegraph/scip-typescript/dist/src/Packages.js" {
  export class Packages {
    constructor(projectRoot: string);
    symbol(fileName: string): { readonly value: string };
  }
}

declare module "@sourcegraph/scip-typescript/dist/src/ProjectIndexer.js" {
  export class ProjectIndexer {
    readonly checker: import("typescript").TypeChecker & {
      getTypeOnlyAliasDeclaration(
        symbol: import("typescript").Symbol,
      ): import("typescript").Declaration | undefined;
    };
    index(): void;
  }
}

declare module "@sourcegraph/scip-typescript/dist/src/FileIndexer.js" {
  type Node = import("typescript").Node;
  type Declaration = import("typescript").Declaration;
  export class FileIndexer {
    readonly document: { readonly relativePath: string };
    readonly sourceInfo: { range(node: Node): number[] | undefined };
    visitSymbolOccurrence(node: Node, symbol: import("typescript").Symbol): void;
    scipSymbol(declaration: Declaration): { readonly value: string };
  }
}
