// scip-typescript publishes no type declarations. These describe what the adapter uses of the
// pinned and patched 0.6.2.
declare module "@sourcegraph/scip-typescript/dist/src/ProjectIndexer.js" {
  import type { Index } from "@scip-code/scip";
  import type {
    Declaration,
    Node,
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
  import type { SourceInfo } from "@sourcegraph/scip-typescript/dist/src/Svelte.js";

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
        sourceInfos: Map<SourceFile, SourceInfo>;
      },
    );
    readonly packages: { selectedSource?: (file: string) => string };
    readonly checker: TypeChecker & {
      getTypeOnlyAliasDeclaration(symbol: Symbol): Declaration | undefined;
    };
    readonly config: ParsedCommandLine;
    readonly options: { readonly cwd: string };
    readonly indexedFiles: ReadonlySet<string>;
    /** Component files, and the framework's declarations beside their transformer. */
    readonly sourceInfos: ReadonlyMap<SourceFile, SourceInfo>;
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

declare module "@sourcegraph/scip-typescript/dist/src/ScipSymbol.js" {
  export class ScipSymbol {
    static empty(): ScipSymbol;
    readonly value: string;
  }
}

declare module "@sourcegraph/scip-typescript/dist/src/Svelte.js" {
  import type { Node, ScriptKind, SourceFile } from "typescript";
  import type { ScipSymbol } from "@sourcegraph/scip-typescript/dist/src/ScipSymbol.js";

  /** Ties a source file of the program to the text that a person wrote. */
  export interface SourceInfo {
    readonly fileName: string;
    readonly originalText: string;
    /** The document's language, where the file name does not give it. */
    readonly language?: string;
    readonly isComponent: boolean;
    /** The transformer rejected the component, which has no document. */
    readonly transformFailed?: boolean;
    /** Some generated text maps to more than one written position and was left out. */
    readonly ambiguousMapping?: boolean;
    /** A declaration file that the project does not use itself. */
    readonly isOwnFramework?: boolean;
    /** The files of the program that hold further modules of the component. */
    readonly parts?: readonly string[];
    range(node: Node): number[] | undefined;
    /** The symbol of a declaration that the indexer cannot name by itself. */
    declarationSymbol(
      node: Node,
      symbolForNode: (node: Node) => ScipSymbol,
    ): ScipSymbol | undefined;
    releaseCaches(): void;
  }

  export interface TransformedComponent {
    code: string;
    parts?: string[];
  }

  export interface IndexedFormat {
    extension: string;
    framework?: string;
    ambientFiles(): string[];
    scriptKind(text: string): ScriptKind;
    transform(fileName: string, text: string): TransformedComponent;
    sourceInfo(sourceFile: SourceFile, text: string, transformed: TransformedComponent): SourceInfo;
  }

  export const componentFormats: IndexedFormat[];
  export function componentPartName(fileName: string, index: number): string;
}
