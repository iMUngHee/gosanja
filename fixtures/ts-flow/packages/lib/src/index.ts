export function scale(n: number): number {
  return n * 2;
}

export class Meter {
  value: number;

  constructor(start: number) {
    this.value = scale(start);
  }
}
