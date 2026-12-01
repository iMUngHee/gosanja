export function scale(n: number): number {
  "use server";
  return n * 2;
}

export class Meter {
  value: number;

  constructor(start: number) {
    this.value = scale(start);
  }
}
