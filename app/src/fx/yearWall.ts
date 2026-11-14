/** 36 wall tiles from a pool of cover `background-image` values, in the markup's order. */
export function yearWall(pool: string[]): string[] {
  const usable = pool.filter((x) => x && x !== "none");
  return Array.from({ length: 36 }, (_, i) => (usable.length ? usable[(i * 5 + Math.floor(i / 9) * 2) % usable.length]! : "none"));
}
