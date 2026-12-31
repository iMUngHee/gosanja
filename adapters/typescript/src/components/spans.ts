/** Offsets into a component's text, in UTF-16 code units, end exclusive. */
export interface Span {
  start: number;
  end: number;
}

/** The text with spaces for everything but the scripts, so that every position in a script
 * stays the component's own. */
export function scriptText(text: string, scripts: readonly Span[]): string {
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

/** Joins neighbouring markup, except across one of `between`: a script or a style. */
export function joined(markup: readonly Span[], between: readonly Span[]): Span[] {
  const spans: Span[] = [];
  for (const { start, end } of markup) {
    const last = spans.at(-1);
    if (last && !between.some((tag) => tag.start >= last.end && tag.end <= start)) last.end = end;
    else spans.push({ start, end });
  }
  return spans;
}
