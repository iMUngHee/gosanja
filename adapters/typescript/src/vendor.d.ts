// scip-typescript publishes no type declarations. These describe the interfaces used from
// Packages.js and FileIndexer.js in the pinned 0.6.2.
declare module "@sourcegraph/scip-typescript/dist/src/Packages.js" {
  export class Packages {
    constructor(projectRoot: string);
    symbol(fileName: string): { readonly value: string };
  }
}

declare module "@sourcegraph/scip-typescript/dist/src/FileIndexer.js" {
  type Node = import("typescript").Node;
  type Symbol = import("typescript").Symbol;
  type Declaration = import("typescript").Declaration;
  export class FileIndexer {
    readonly checker: import("typescript").TypeChecker & {
      getTypeOnlyAliasDeclaration(symbol: Symbol): Declaration | undefined;
    };
    readonly document: { readonly relativePath: string };
    readonly sourceInfo: { range(node: Node): number[] | undefined };
    visitSymbolOccurrence(node: Node, symbol: Symbol): void;
    scipSymbol(declaration: Declaration): { readonly value: string };
  }
}
