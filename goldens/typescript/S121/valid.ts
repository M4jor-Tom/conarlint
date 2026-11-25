export function count(values: number[]): number {
  let total = 0;
  for (const value of values) {
    if (value > 0) {
      total++;
    } else if (value < 0) {
      total--;
    }
  }
  return total;
}
