/** The index of the centre closest to `x`; the first of equals, so a row with no layout still answers predictably. -1 for none. */
export function nearestX(centres: ReadonlyArray<number>, x: number): number {
  let best = -1;
  let gap = Infinity;
  centres.forEach((c, i) => {
    const d = Math.abs(c - x);
    if (d < gap) {
      gap = d;
      best = i;
    }
  });
  return best;
}

/** One step along a row of `count` stops from `index`; null at either end (the press stays put). */
export function stepInRow(count: number, index: number, d: 1 | -1): number | null {
  const next = index + d;
  return next < 0 || next >= count ? null : next;
}

export type Stage = "chips" | "hero" | "pick" | "head" | "up";

const BELOW: Readonly<Record<Stage, Stage | null>> = { chips: "hero", hero: "pick", pick: "up", head: "up", up: null };
const ABOVE: Readonly<Record<Stage, Stage | null>> = { chips: null, hero: "chips", pick: "hero", head: "pick", up: "head" };

/** The stage a vertical press goes to: the time chips sit above the hero, Down from picks skips Up next's header, Up from the covers visits it, empty stages are passed over. */
export function nextStage(from: Stage, d: 1 | -1, filled: (s: Stage) => boolean): Stage | null {
  const table = d === 1 ? BELOW : ABOVE;
  let s = table[from];
  while (s && !filled(s)) s = table[s];
  return s;
}
