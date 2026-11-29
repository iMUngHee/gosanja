import * as lib from "../packages/lib/src/index.js";
import { Meter, scale } from "../packages/lib/src/index.js";
import { onlyImported } from "../extra/only-imported.js";
import { legacyTotal } from "./legacy.js";
import { Gauge, Plain, ns, tally } from "./shapes.js";

export function count(text: string): number {
  return text.length;
}

export function emoji(): number {
  return count("🦀🦀") + count("ok");
}

export const twiceTop = (n: number): number => count("t") * n;

export const table = { first: count("a") };

function tag(strings: TemplateStringsArray): number {
  return strings.length;
}

function make(): (n: number) => number {
  return (n) => n;
}

async function* source(): AsyncGenerator<number> {
  yield 1;
  yield* [2, 3];
}

export async function flow(items: number[], x?: Gauge): Promise<number> {
  let total = 0;
  if (items.length === 0) {
    return scale(0);
  } else if (items.length === 1) {
    total = count("one");
  } else {
    total = tally(items.length);
  }
  switch (total) {
    case 0:
      break;
    default:
      total = total > 1 ? count("many") : count("few");
  }
  try {
    total += onlyImported();
  } catch (error) {
    throw error;
  } finally {
    total += 1;
  }
  for (let i = 0; i < items.length; i++) {
    if (i > 2) continue;
  }
  for (const key in table) {
    total += key.length;
  }
  for (const item of items) {
    total += item;
  }
  for await (const item of source()) {
    total += item;
  }
  while (total > 100) {
    total -= 10;
  }
  do {
    total -= 1;
  } while (total > 50);
  total += x?.read() ?? 0;
  total += new Meter(2).value + new lib.Meter(3).value + new Plain().size;
  total += ns() + tag`x`;
  total += legacyTotal([1, 2]);
  const twice = (n: number) => count("w") * n;
  function local(n: number): number {
    return count("l") + n;
  }
  const helper = {
    run(n: number) {
      return count("h") + n;
    },
  };
  total += twice(1) + local(2) + helper.run(3);
  total += make()(4) + [count][0]("e") + count!("n");
  total += (count as (t: string) => number)("as");
  total += (count satisfies (t: string) => number)("sat");
  total += (0, count)("comma");
  const mod = await import("./shapes.js");
  total += mod.tally(1) && (await later());
  return total;
}

async function later(): Promise<number> {
  return 0;
}
