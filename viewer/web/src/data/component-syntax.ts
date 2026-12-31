interface Region {
  from: number;
  to: number;
  /** `expression` can hold elements, which `script` cannot. */
  kind: "script" | "expression" | "string" | "comment" | "keyword" | "type";
}

/** The parts of a Svelte or Astro component that have a color, in source order and without
 * overlaps. Code that does not close is left out. */
export function componentRegions(text: string): Region[] {
  return new ComponentScanner(text).scan();
}

const SPACE = /\s/;
const TAG = /<\/?([a-z][\w$.:-]*)/iy;
const BLOCK = /\s*[#:@][a-z]+(?:\s+if\b)?/y;
const BLOCK_END = /\{\s*(\/(?:if|each|await|key|snippet))\s*\}/y;

class ComponentScanner {
  private readonly regions: Region[] = [];
  private at = 0;

  private readonly text: string;
  private readonly code: CodeScanner;

  constructor(text: string) {
    this.text = text;
    this.code = new CodeScanner(text);
  }

  scan(): Region[] {
    const fence = /^\s*---/.exec(this.text);
    const end = fence ? this.text.indexOf("\n---", fence[0].length - 1) : -1;
    if (fence && end >= 0) {
      this.add("script", fence[0].length, end);
      this.at = end + 4;
    }
    while (this.at < this.text.length) {
      const character = this.text[this.at]!;
      if (character === "<") this.markup();
      else if (character !== "{" || !this.expression()) this.at++;
    }
    return this.regions;
  }

  private match(pattern: RegExp) {
    pattern.lastIndex = this.at;
    return pattern.exec(this.text);
  }

  private add(kind: Region["kind"], from: number, to: number) {
    if (to > from) this.regions.push({ from, to, kind });
  }

  /** Reads `<`, with the comment, tag or script that it starts. */
  private markup() {
    if (this.text.startsWith("<!--", this.at)) {
      this.comment("-->", 4);
      return;
    }
    const tag = this.match(TAG);
    if (!tag) {
      this.at++;
      return;
    }
    const [whole, name] = tag;
    this.at += whole.length;
    this.add("type", this.at - name!.length, this.at);
    this.attributes();
    const holdsText = name === "script" || name === "style";
    if (!holdsText || whole[1] === "/" || this.text[this.at - 2] === "/")
      return;
    const close = this.text.indexOf(`</${name}`, this.at);
    const to = close < 0 ? this.text.length : close;
    if (name === "script") this.add("script", this.at, to);
    this.at = to;
  }

  private comment(close: string, opened: number) {
    const from = this.at;
    const end = this.text.indexOf(close, from + opened);
    this.at = end < 0 ? this.text.length : end + close.length;
    this.add("comment", from, this.at);
  }

  /** Reads from behind a tag's name to behind its `>`. */
  private attributes() {
    while (this.at < this.text.length) {
      const character = this.text[this.at]!;
      if (character === ">") {
        this.at++;
        return;
      }
      if (character === '"' || character === "'") this.attribute(character);
      else if (character === "`") {
        const to = this.code.end(this.at);
        if (to !== undefined) this.add("expression", this.at, to);
        this.at = to ?? this.at + 1;
      } else if (
        character === "/" &&
        SPACE.test(this.text[this.at - 1]!) &&
        "/*".includes(this.text[this.at + 1] ?? " ")
      )
        this.comment(this.text[this.at + 1] === "*" ? "*/" : "\n", 2);
      else if (character !== "{" || !this.expression()) this.at++;
    }
  }

  /** Reads a quoted value, in which Svelte replaces `{...}`. */
  private attribute(quote: string) {
    let from = this.at++;
    while (this.at < this.text.length && this.text[this.at] !== quote) {
      const before = this.at;
      const index = this.regions.length;
      if (this.text[this.at] !== "{" || !this.expression()) {
        this.at++;
        continue;
      }
      if (before > from)
        this.regions.splice(index, 0, { from, to: before, kind: "string" });
      from = this.at;
    }
    this.at = Math.min(this.at + 1, this.text.length);
    this.add("string", from, this.at);
  }

  /** Reads the `{...}` that starts here, and says whether it closes. */
  private expression(): boolean {
    const blockEnd = this.match(BLOCK_END);
    if (blockEnd) {
      const word = this.at + blockEnd[0].indexOf("/");
      this.add("keyword", word, word + blockEnd[1]!.length);
      this.at += blockEnd[0].length;
      return true;
    }
    const end = this.code.end(this.at);
    if (end === undefined) return false;
    this.at++;
    const block = this.match(BLOCK);
    if (block) {
      const word = block[0].trimStart();
      const to = this.at + block[0].length;
      this.add("keyword", to - word.length, to);
      this.at = to;
    }
    this.add("expression", this.at, end - 1);
    this.at = end;
    return true;
  }
}

/** Finds the ends of code in a text. */
class CodeScanner {
  private readonly text: string;
  // Code that does not close is read up to the end of the text, and what follows its start is then
  // read again. This bounds the characters read in vain.
  private allowance: number;

  constructor(text: string) {
    this.text = text;
    this.allowance = 8 * text.length + 100_000;
  }

  /** The offset behind the end of the `{...}` or template string that starts at `open`. */
  end(open: number): number | undefined {
    if (this.allowance <= 0) return undefined;
    const { text } = this;
    // The braces and template strings that are open.
    const inside: string[] = [];
    // What stands before a slash tells a regular expression from a division. An arrow counts as "=".
    let previous = "";
    for (let at = open; at < text.length; at++) {
      const character = text[at]!;
      const template = inside.at(-1) === "`";
      if (character === "\\") at++;
      else if (character === "`") {
        if (template) inside.pop();
        else inside.push(character);
      } else if (template) {
        if (character !== "$" || text[at + 1] !== "{") continue;
        inside.push("{");
        at++;
        previous = "{";
        continue;
      } else if (character === "{") inside.push(character);
      else if (character === "}") inside.pop();
      else if (character === "/" && text[at + 1] === "*") {
        const close = text.indexOf("*/", at + 2);
        at = close < 0 ? text.length : close + 1;
        continue;
      } else if (
        character === "/" &&
        text[at + 1] === "/" &&
        text[at - 1] !== ":"
      ) {
        const line = text.indexOf("\n", at);
        at = line < 0 ? text.length : line;
        continue;
      } else if (character === '"' || character === "'")
        at = this.quoted(at) ?? at;
      else if (character === "/" && "(,=:[!&|?{;".includes(previous))
        at = this.regularExpression(at) ?? at;
      else if (SPACE.test(character)) continue;
      if (inside.length === 0) return at + 1;
      previous = character === ">" && text[at - 1] === "=" ? "=" : character;
    }
    this.allowance -= text.length - open;
    return undefined;
  }

  /** The offset of the quote that ends a string. An element's text can hold an apostrophe. */
  private quoted(open: number): number | undefined {
    return this.onLine(open, (character) => character === this.text[open]);
  }

  private regularExpression(open: number): number | undefined {
    let inClass = false;
    return this.onLine(open, (character) => {
      if (character === "[") inClass = true;
      else if (character === "]") inClass = false;
      return character === "/" && !inClass;
    });
  }

  /** The offset of the first character behind `open` that ends a literal of one line. */
  private onLine(
    open: number,
    ends: (character: string) => boolean,
  ): number | undefined {
    if (this.allowance <= 0) return undefined;
    let at = open + 1;
    for (; at < this.text.length; at++) {
      const character = this.text[at]!;
      if (character === "\n") break;
      if (character === "\\") at++;
      else if (ends(character)) return at;
    }
    this.allowance -= at - open;
    return undefined;
  }
}
