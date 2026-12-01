// The index as scip-typescript writes it: several `Index` messages one after another, each a
// sequence of top-level fields (1 metadata, 2 documents, 3 external symbols). The adapter reads
// it field by field and writes back the bytes of every field it keeps, so an index it drops
// nothing from is copied byte for byte.

import { fromBinary } from "@bufbuild/protobuf";
import { BinaryReader, WireType } from "@bufbuild/protobuf/wire";
import {
  type Document,
  DocumentSchema,
  type Metadata,
  MetadataSchema,
  type SymbolInformation,
  SymbolInformationSchema,
} from "@scip-code/scip";

const METADATA = 1;
const DOCUMENTS = 2;
const EXTERNAL_SYMBOLS = 3;

/** A document the base layer publishes, with the text its positions count in. */
export interface Admitted {
  rel: string;
  abs: string;
  text: string;
  document: Document;
}

/** One top-level field of the stream, with its bytes as written. */
export interface Field {
  number: number;
  bytes: Uint8Array;
  /** The decoded document, for a documents field. */
  document?: Document;
  /** The decoded symbol, for an external symbols field. */
  external?: SymbolInformation;
}

export interface Stream {
  fields: Field[];
  metadata: Metadata[];
}

/** Splits `data` into its top-level fields and decodes the metadata and documents. Throws on
 * malformed wire data. */
export function readStream(data: Uint8Array): Stream {
  const reader = new BinaryReader(data);
  const fields: Field[] = [];
  const metadata: Metadata[] = [];
  while (reader.pos < reader.len) {
    const start = reader.pos;
    const [number, wireType] = reader.tag();
    let payload: Uint8Array | undefined;
    if (wireType === WireType.LengthDelimited) {
      payload = reader.bytes();
    } else {
      reader.skip(wireType, number);
    }
    const field: Field = { number, bytes: data.subarray(start, reader.pos) };
    if (number === DOCUMENTS && payload !== undefined) {
      field.document = fromBinary(DocumentSchema, payload);
    } else if (number === EXTERNAL_SYMBOLS && payload !== undefined) {
      field.external = fromBinary(SymbolInformationSchema, payload);
    } else if (number === METADATA && payload !== undefined) {
      metadata.push(fromBinary(MetadataSchema, payload));
    }
    fields.push(field);
  }
  return { fields, metadata };
}

/** The bytes of the fields `keep` accepts, in their order. */
export function writeStream(fields: Field[], keep: (field: Field) => boolean): Uint8Array {
  const kept = fields.filter(keep);
  const out = new Uint8Array(kept.reduce((size, field) => size + field.bytes.length, 0));
  let at = 0;
  for (const field of kept) {
    out.set(field.bytes, at);
    at += field.bytes.length;
  }
  return out;
}
