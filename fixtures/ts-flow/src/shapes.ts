export function ns(): number {
  return 1;
}

export namespace ns {
  export const k = 2;
}

export function tally(n: number): number;
export function tally(n: string): number;
export function tally(n: number | string): number {
  return typeof n === "number" ? n : n.length;
}

export interface Shape {
  area(): number;
}

export interface Shape {
  name: string;
}

declare const BUILD: string;

export let counter = 0;

function memo<T>(target: T, _context: ClassMethodDecoratorContext): T {
  return target;
}

const registry = {
  tag(label: string) {
    return <T>(target: T, _context: ClassDecoratorContext): T => target;
  },
};

export abstract class Base {
  protected level: number;

  constructor(level: number) {
    this.level = level;
  }

  describe(): number {
    return this.level;
  }

  abstract area(): number;
}

@registry.tag("gauge")
export class Gauge extends Base implements Shape {
  #secret = 1;
  static readonly unit = "g";
  accessor label = "gauge";
  name = "gauge";

  constructor(level: number) {
    super(level);
  }

  @memo
  read(): number {
    return super.describe() + this.#secret;
  }

  override describe(): number {
    return this.level + counter;
  }

  area(): number {
    return BUILD.length;
  }

  get double(): number {
    return this.read() * 2;
  }

  set double(value: number) {
    this.level = value / 2;
  }
}

export class Plain {
  size = tally("abc");
}

export default function makePlain(): Plain {
  return new Plain();
}
