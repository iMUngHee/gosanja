import * as fs from "node:fs";
import * as path from "node:path";
import { create, toBinary } from "@bufbuild/protobuf";
import {
  DocumentSchema,
  IndexSchema,
  MetadataSchema,
  OccurrenceSchema,
  SymbolInformationSchema,
  SymbolRole,
  ToolInfoSchema,
} from "@scip-code/scip";
import { INDEXER_VERSION } from "../../src/indexer.ts";

export function fabricated(
  dir: string,
  parts: {
    /** The tool the metadata names, scip-typescript by default; null for none. */
    tool?: string | null;
    version?: string;
    /** How many metadata records the stream holds, one by default. */
    metadata?: number;
    documents?: readonly { readonly path: string; readonly symbols: readonly string[] }[];
    externals?: readonly string[];
  },
): string {
  const metadata = create(IndexSchema, {
    metadata:
      parts.tool === null
        ? create(MetadataSchema, {})
        : create(MetadataSchema, {
            toolInfo: create(ToolInfoSchema, {
              name: parts.tool ?? "scip-typescript",
              version: parts.version ?? INDEXER_VERSION,
            }),
          }),
  });
  const chunks: Uint8Array[] = [];
  for (let i = 0; i < (parts.metadata ?? 1); i++) chunks.push(toBinary(IndexSchema, metadata));
  if (parts.externals !== undefined) {
    chunks.push(
      toBinary(
        IndexSchema,
        create(IndexSchema, {
          externalSymbols: parts.externals.map((symbol) =>
            create(SymbolInformationSchema, { symbol }),
          ),
        }),
      ),
    );
  }
  for (const document of parts.documents ?? []) {
    chunks.push(
      toBinary(
        IndexSchema,
        create(IndexSchema, {
          documents: [
            create(DocumentSchema, {
              relativePath: document.path,
              occurrences: document.symbols.map((symbol, line) =>
                create(OccurrenceSchema, {
                  symbol,
                  range: [line, 0, 1],
                  symbolRoles: SymbolRole.Definition,
                }),
              ),
            }),
          ],
        }),
      ),
    );
  }
  const file = path.join(dir, `index-${Math.random().toString(36).slice(2)}.scip`);
  fs.writeFileSync(file, Buffer.concat(chunks));
  return file;
}

export const MODULE = "scip-typescript npm ts-basic 1.0.0 src/`index.ts`/";
