// Component files: markup and script in one file, which the indexer reads through TypeScript
// that the format's own transformer generates. A format is added here for the compiler
// configuration, the admission and the syntax layer. The indexer has a list of its own, to which
// a format's `indexerModule` adds it.

import { astro } from "./components/astro.ts";
import type { Span } from "./components/spans.ts";
import type { Tool } from "./contract.ts";
import { svelte } from "./components/svelte.ts";

/** What is written where in a component, each list in source order and without overlaps. */
export interface Component {
  typescript: boolean;
  /** The code of its scripts, without the tags. */
  scripts: Span[];
  /** Markup that holds code, which the syntax layer does not read. */
  markup: Span[];
  /** The names of the components it renders, where the indexer does not see them as JSX. For a
   * member name, the last part. */
  tags: Span[];
}

export interface ComponentFormat {
  extension: string;
  /** The program that generates the TypeScript. */
  transformer(): Tool;
  /** The module that adds the format to the pinned indexer, unless the indexer has it. */
  indexerModule?: string;
  /** Reads a component, or gives nothing where the format's own parser rejects it. */
  read(text: string): Component | undefined;
}

const FORMATS: readonly ComponentFormat[] = [astro, svelte];

export const COMPONENT_EXTENSIONS: readonly string[] = FORMATS.map((format) => format.extension);

export function componentFormat(file: string): ComponentFormat | undefined {
  return FORMATS.find((format) => file.endsWith(format.extension));
}
