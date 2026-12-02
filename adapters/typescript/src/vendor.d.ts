// scip-typescript publishes no type declarations. These describe the interfaces used from
// Packages.js, FileIndexer.js and ProjectIndexer.js in the pinned 0.6.2.
declare module "@sourcegraph/scip-typescript/dist/src/Packages.js" {
  export class Packages {
    constructor(projectRoot: string);
    symbol(fileName: string): { readonly value: string };
  }
}

declare module "@sourcegraph/scip-typescript/dist/src/ProjectIndexer.js" {
  import type { Index } from "@scip-code/scip";
  import type {
    Declaration,
    ParsedCommandLine,
    SourceFile,
    ScriptTarget,
    StringLiteralLike,
    ResolvedModuleWithFailedLookupLocations,
    Symbol,
    TypeChecker,
    CreateSourceFileOptions,
    CompilerHost,
  } from "typescript";

  export class ProjectIndexer {
    constructor(
      config: ParsedCommandLine,
      options: {
        cwd: string;
        projectRoot: string;
        projectDisplayName: string;
        progressBar: boolean;
        globalCaches: boolean;
        configureHost?: (host: CompilerHost) => void;
        maxFileByteSizeNumber: number;
        writeIndex: (index: Index) => void;
      },
      cache: {
        sources: Map<string, [SourceFile | undefined, ScriptTarget | CreateSourceFileOptions]>;
        parsedCommandLines: Map<string, ParsedCommandLine>;
        indexedFiles: Set<string>;
        sourceInfos: Map<SourceFile, unknown>;
      },
    );
    readonly checker: TypeChecker & {
      getTypeOnlyAliasDeclaration(symbol: Symbol): Declaration | undefined;
    };
    readonly config: ParsedCommandLine;
    readonly options: { readonly cwd: string };
    readonly indexedFiles: ReadonlySet<string>;
    readonly program: {
      getSourceFile(
        fileName: string,
      ): (SourceFile & { readonly imports: readonly StringLiteralLike[] }) | undefined;
      getResolvedModuleFromModuleSpecifier(
        specifier: StringLiteralLike,
        sourceFile: SourceFile,
      ): ResolvedModuleWithFailedLookupLocations | undefined;
    };
    index(): void;
  }
}

declare module "@sourcegraph/scip-typescript/dist/src/FileIndexer.js" {
  type Node = import("typescript").Node;
  type Declaration = import("typescript").Declaration;
  export function mergedLocalValue(
    checker: import("typescript").TypeChecker,
    node: Node,
  ): import("typescript").Symbol | undefined;
  export function resolvedJsxIntersectionMember(
    checker: import("typescript").TypeChecker,
    node: Node,
    declarations: readonly Declaration[],
  ): Declaration | null | undefined;
  export class FileIndexer {
    readonly document: { readonly relativePath: string };
    readonly sourceInfo: { range(node: Node): number[] | undefined };
    visitSymbolOccurrence(node: Node, symbol: import("typescript").Symbol): void;
    scipSymbol(declaration: Declaration): { readonly value: string };
  }
}
