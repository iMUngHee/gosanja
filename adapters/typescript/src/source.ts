// Source text the engine and TypeScript count alike. TypeScript strips a leading byte order
// mark and ends a line at a lone CR, U+2028 and U+2029, where the engine counts columns from
// the first byte and ends a line at LF alone; positions in such a file would name the wrong
// text. A file that is not UTF-8 has no text to count in.

const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

export type Source = { ok: true; text: string } | { ok: false; code: string };

/** Reads `bytes` as source text, or says why its positions cannot be trusted. */
export function readSource(bytes: Uint8Array): Source {
  let text: string;
  try {
    text = decoder.decode(bytes);
  } catch {
    return { ok: false, code: "source-not-utf8" };
  }
  if (text.startsWith("\uFEFF") || /\r(?!\n)|[\u2028\u2029]/.test(text)) {
    return { ok: false, code: "source-unsupported" };
  }
  return { ok: true, text };
}
