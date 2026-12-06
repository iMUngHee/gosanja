import type { Location } from "../../bindings/gosanja_web.js";

export function fileLine(location: Location): string {
  return location.file + ":" + (location.line + 1);
}

export function positionLabel(location: Location): string {
  return (
    fileLine(location) +
    (location.column === undefined ? "" : ":" + (location.column + 1))
  );
}

export class SourceText {
  readonly starts: number[] = [];

  readonly text: string;

  constructor(text: string) {
    this.text = text;
    this.starts.push(0);
    for (
      let newline = text.indexOf("\n");
      newline >= 0;
      newline = text.indexOf("\n", newline + 1)
    ) {
      this.starts.push(newline + 1);
    }
  }

  line(number: number): string {
    const start = this.starts[number] ?? this.text.length;
    const next = this.starts[number + 1];
    const end = next ?? this.text.length;
    return this.text.slice(start, end).replace(/\r?\n$/, "");
  }

  previewLine(number: number): string | undefined {
    return this.starts[number] === undefined ? undefined : this.line(number);
  }

  lineAt(offset: number): number {
    let first = 0;
    let last = this.starts.length;
    while (last - first > 1) {
      const mid = first + Math.floor((last - first) / 2);
      if (this.starts[mid] <= offset) first = mid;
      else last = mid;
    }
    return first;
  }

  // Textareas normalize CRLF to LF. Restore the original offsets when copying.
  copiedSelection(start: number, end: number): string {
    const original = this.text;
    let normalized = 0;
    let offset = 0;
    let before = start;
    let after = end;
    for (
      let pair = original.indexOf("\r\n");
      pair >= 0;
      pair = original.indexOf("\r\n", offset)
    ) {
      normalized += pair - offset;
      if (normalized >= end) break;
      if (normalized < start) before++;
      after++;
      normalized++;
      offset = pair + 2;
    }
    return original.slice(before, after);
  }
}
