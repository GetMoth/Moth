export type DisplayMode = "auto" | "tv" | "desktop";

export const TV_UA = /PlayStation|Xbox|SMART-TV|SmartTV|Tizen|Web0S|webOS|BRAVIA|AFT[A-Z]|CrKey|Android TV|GoogleTV|HbbTV|NetCast|Roku/i;

export function detectTv(mode: DisplayMode, ua: string, search: string, deck = false): boolean {
  if (mode === "tv") return true;
  if (mode === "desktop") return false;
  return deck || /[?&]tv=1/.test(search) || TV_UA.test(ua);
}

const TV_DESIGN_WIDTH = 1920;
const DECK_LAYOUT = 0.75;

/** A TV scales with its width (1.5 at 1920) and never below 1.25. A Deck is that same TV layout at 0.75, so 1280 wide is 1.125. */
export function tvScale(viewportWidth: number, textScale = 1, deck = false): number {
  const tvAtDesign = TV_DESIGN_WIDTH / 1280;
  const s = deck ? Math.min(2, (viewportWidth / 1280) * tvAtDesign * DECK_LAYOUT) * textScale : Math.max(1.25, Math.min(2, viewportWidth / 1280)) * textScale;
  return Math.round(s * 100) / 100;
}

export type Box = { x: number; y: number; w: number; h: number };
export type Dir = readonly [number, number];

export const ARROWS: Record<string, Dir> = { ArrowUp: [0, -1], ArrowDown: [0, 1], ArrowLeft: [-1, 0], ArrowRight: [1, 0] };

/** A candidate counts as "in that direction" within this half-angle of the direction (tan 50 degrees). */
export const CONE = Math.tan((50 * Math.PI) / 180);

function sharesLane(from: Box, r: Box, dir: Dir): boolean {
  return dir[0] !== 0 ? r.y < from.y + from.h && r.y + r.h > from.y : r.x < from.x + from.w && r.x + r.w > from.x;
}

/** The nearest box in the direction, or -1. Only boxes inside the 50 degree cone, or sharing the mover's row or column, are
 *  candidates: a press at the end of a row stays put instead of jumping to something far off to one side. */
export function pickNext(from: Box, candidates: ReadonlyArray<Box>, dir: Dir): number {
  const ax = from.x + from.w / 2;
  const ay = from.y + from.h / 2;
  let best = -1;
  let bestScore = Infinity;
  candidates.forEach((r, i) => {
    const dx = r.x + r.w / 2 - ax;
    const dy = r.y + r.h / 2 - ay;
    const along = dx * dir[0] + dy * dir[1];
    if (along <= 2) return;
    const across = Math.abs(dx * dir[1]) + Math.abs(dy * dir[0]);
    if (across > along * CONE && !sharesLane(from, r, dir)) return;
    const score = along + across * 2.2;
    if (score < bestScore) {
      bestScore = score;
      best = i;
    }
  });
  return best;
}
