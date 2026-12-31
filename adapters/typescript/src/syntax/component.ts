// What the syntax layer adds for a component file. Its scripts are read as a source file whose
// other text is blank. Its markup is not read: it is marked unknown where it holds code.

import ts from "typescript";
import type { Component, ComponentFormat } from "../components.ts";
import { scriptText } from "../components/spans.ts";
import type { OutlineNode } from "./outline.ts";
import { rangeOf } from "../ranges.ts";
import { compareRange, type IndexedDocument } from "./positions.ts";
import type { RenderSite } from "./renders.ts";

export interface ComponentSource {
  component: Component;
  sf: ts.SourceFile;
}

/** A component's scripts as one source file at the component's positions, or undefined when the
 * format's parser rejects the text. */
export function componentSource(
  file: string,
  text: string,
  format: ComponentFormat,
): ComponentSource | undefined {
  const component = format.read(text);
  if (component === undefined) return undefined;
  const sf = ts.createSourceFile(
    file,
    scriptText(text, component.scripts),
    {
      languageVersion: ts.ScriptTarget.Latest,
      // A component is a module, even one that imports nothing and awaits at its top level.
      setExternalModuleIndicator: (source) => {
        Object.assign(source, { externalModuleIndicator: true });
      },
    },
    true,
    component.typescript ? ts.ScriptKind.TS : ts.ScriptKind.JS,
  );
  return { component, sf };
}

/** The module's outline with the markup in its place. */
export function withMarkup(
  outline: OutlineNode[],
  { component, sf }: ComponentSource,
): OutlineNode[] {
  const markup = component.markup.map(({ start, end }): OutlineNode => ({
    k: "opaque",
    range: rangeOf(sf, start, end),
  }));
  return [...outline, ...markup].sort((a, b) => compareRange(a.range, b.range));
}

/** The components a component's tags refer to, where the index gives one value for the tag. */
export function componentRenders(
  { component, sf }: ComponentSource,
  index: IndexedDocument,
): RenderSite[] {
  return component.tags.flatMap(({ start, end }) => {
    const range = rangeOf(sf, start, end);
    const [symbol, ...others] = index.referencesAt(range);
    return symbol === undefined || others.length > 0 ? [] : [{ range, symbol }];
  });
}
