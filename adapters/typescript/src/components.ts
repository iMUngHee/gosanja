// Component files: markup and script in one file, which the indexer reads through TypeScript
// that the format's own transformer generates. A format is added here for the compiler
// configuration, the admission and the syntax layer, and in components/observer.ts for the
// indexer.

import type { Tool } from "./contract.ts";
import { svelte } from "./components/svelte.ts";

/** Offsets into a component's text, in UTF-16 code units, end exclusive. */
export interface Span {
  start: number;
  end: number;
}

/** What is written where in a component, each list in source order and without overlaps. */
export interface Component {
  typescript: boolean;
  /** The code of its scripts, without the tags. */
  scripts: Span[];
  /** Markup that holds code, which the syntax layer does not read. */
  markup: Span[];
  /** The names of the components it renders. For a member name, the last part. */
  tags: Span[];
}

export interface ComponentFormat {
  extension: string;
  /** The program that generates the TypeScript. */
  transformer(): Tool;
  /** Reads a component, or gives nothing where the format's own parser rejects it. */
  read(text: string): Component | undefined;
}

const FORMATS: readonly ComponentFormat[] = [svelte];

export const COMPONENT_EXTENSIONS: readonly string[] = FORMATS.map((format) => format.extension);

export function componentFormat(file: string): ComponentFormat | undefined {
  return FORMATS.find((format) => file.endsWith(format.extension));
}

/** The text with spaces for everything but the scripts, so that every position in a script
 * stays the component's own. */
export function scriptText(text: string, scripts: Span[]): string {
  const blank = (start: number, end: number): string =>
    text.slice(start, end).replace(/[^\n]/g, " ");
  let written = "";
  let at = 0;
  for (const { start, end } of scripts) {
    written += blank(at, start) + text.slice(start, end);
    at = end;
  }
  return written + blank(at, text.length);
}
