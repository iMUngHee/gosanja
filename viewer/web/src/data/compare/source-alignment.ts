export type AlignedRow =
  | { kind: "same" | "changed"; old: number; new: number }
  | { kind: "added"; old: null; new: number }
  | { kind: "removed"; old: number; new: null };

export type Alignment =
  { kind: "aligned"; rows: AlignedRow[] } | { kind: "limit" };

const maxLines = 100_000;
const maxCells = 4_000_000;

// Compare display lines and keep source coordinates independent of alignment.
// Common leading and trailing lines are excluded from the LCS work budget.
export function alignLines(
  old: readonly string[],
  next: readonly string[],
): Alignment {
  if (old.length + next.length > maxLines) return { kind: "limit" };
  let prefix = 0;
  while (
    prefix < old.length &&
    prefix < next.length &&
    old[prefix] === next[prefix]
  )
    prefix++;
  let aEnd = old.length;
  let bEnd = next.length;
  while (aEnd > prefix && bEnd > prefix && old[aEnd - 1] === next[bEnd - 1]) {
    aEnd--;
    bEnd--;
  }
  const length = aEnd - prefix;
  const width = bEnd - prefix + 1;
  if ((length + 1) * width > maxCells) return { kind: "limit" };
  const lcs = new Uint32Array((length + 1) * width);
  for (let a = length - 1; a >= 0; a--) {
    for (let b = width - 2; b >= 0; b--) {
      const index = a * width + b;
      lcs[index] =
        old[prefix + a] === next[prefix + b]
          ? lcs[index + width + 1]! + 1
          : Math.max(lcs[index + width]!, lcs[index + 1]!);
    }
  }
  const rows: AlignedRow[] = [];
  const same = (a: number, b: number) =>
    rows.push({ kind: "same", old: a, new: b });
  const changes = (a: number, b: number, stopA: number, stopB: number) => {
    while (a < stopA && b < stopB)
      rows.push({ kind: "changed", old: a++, new: b++ });
    while (a < stopA) rows.push({ kind: "removed", old: a++, new: null });
    while (b < stopB) rows.push({ kind: "added", old: null, new: b++ });
  };
  for (let i = 0; i < prefix; i++) same(i, i);
  let a = prefix;
  let b = prefix;
  let oldStart = a;
  let newStart = b;
  while (a < aEnd && b < bEnd) {
    if (old[a] === next[b]) {
      changes(oldStart, newStart, a, b);
      same(a++, b++);
      oldStart = a;
      newStart = b;
    } else {
      const index = (a - prefix) * width + b - prefix;
      if (lcs[index + width]! >= lcs[index + 1]!) a++;
      else b++;
    }
  }
  changes(oldStart, newStart, aEnd, bEnd);
  for (let i = aEnd; i < old.length; i++) same(i, bEnd + i - aEnd);
  return { kind: "aligned", rows };
}
