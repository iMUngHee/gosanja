var seed = 1;

export function legacyTotal(values) {
  let sum = seed;
  for (const v of values) {
    sum += v;
  }
  return sum;
}

export default function () {
  return legacyTotal([]);
}
