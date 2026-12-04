import type { FirstRunCoverLight } from "../../bindings/FirstRunCoverLight";

/** The cover field's brightness comes straight from the view; a game that was never played also loses some colour. */
export function coverFilter(c: Pick<FirstRunCoverLight, "brightness" | "lit">): string {
  return c.lit ? `brightness(${c.brightness})` : `brightness(${c.brightness}) saturate(0.55)`;
}

const hash = (s: string): number => {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
  return h >>> 0;
};

/** The most played game: the first cover when it has hours, since the view lists covers by hours played. */
export const heroOf = (covers: readonly FirstRunCoverLight[]): FirstRunCoverLight | null => (covers[0] && covers[0].hours > 0 ? covers[0] : null);

/** A stable scatter so lit and dim covers mix across the field; the hero is put at `heroAt` where the field is brightest. */
export function arrange(covers: readonly FirstRunCoverLight[], heroAt = 0): FirstRunCoverLight[] {
  const hero = heroOf(covers);
  const rest = covers.filter((c) => c !== hero).sort((a, b) => hash(a.appid) - hash(b.appid));
  if (hero) rest.splice(Math.min(heroAt, rest.length), 0, hero);
  return rest;
}

/** The most covers the field puts in the page, so a 600-cover sample is never drawn whole; `wallView` says which of them are in view. */
export const FIELD_DOM_MAX = 260;

/** Covers that kept their place: `placed` (appids, in order) first, then covers new to the wall in the same stable scatter, so a cover never
 * moves once it is on the wall. The first fill is `arrange`d, with the hero at `heroAt`. A hero whose slot is not `shown` (off the screen, or
 * past the covers the page draws) trades places with the cover at `heroAt`, so the most played game is always in view. */
export function placeStable(
  placed: readonly string[],
  covers: readonly FirstRunCoverLight[],
  heroAt = 0,
  shown: (slot: number) => boolean = (slot) => slot < FIELD_DOM_MAX,
): FirstRunCoverLight[] {
  if (placed.length === 0) return arrange(covers, heroAt);
  const byId = new Map(covers.map((c) => [c.appid, c]));
  const known = new Set(placed);
  const kept = placed.flatMap((id) => byId.get(id) ?? []);
  const fresh = covers.filter((c) => !known.has(c.appid)).sort((a, b) => hash(a.appid) - hash(b.appid));
  const out = [...kept, ...fresh];
  const hero = heroOf(covers);
  const at = hero ? out.indexOf(hero) : -1;
  if (hero && at !== heroAt && !shown(at) && out[heroAt]) [out[heroAt], out[at]] = [hero, out[heroAt]];
  return out;
}

/** Below this many covers the wall is a centred grid of large covers rather than the tilted field. */
export const WALL_SMALL = 30;

/** Cover width that fills the tilted field over a `w` x `h` window with `n` covers: 92px for a big library, up to 220px (250px below `WALL_SMALL`). */
export function fieldCoverWidth(n: number, w: number, h: number): number {
  const area = w * 1.3 * (h * 1.35);
  return Math.round(Math.max(92, Math.min(n < WALL_SMALL ? 250 : 220, Math.sqrt(area / (Math.max(1, n) * 2.05)))));
}

export type WallLayout = { width: number; cols: number; small: boolean; left: number; top: number; origin: number | null };

const TILT = (-7 * Math.PI) / 180;
const SIN = Math.sin(TILT);
const COS = Math.cos(TILT);
const gridWidth = (width: number, cols: number) => cols * width + (cols - 1) * width * 0.17;

/** Where the wall sits: covers `width` wide in `cols` columns, centred on the window for a small library. A big one is turned about the
 * window's middle height (`origin`, px from the grid's top) and placed so its top edge crosses the window's left side 60px above it,
 * however tall the grid is. */
export function wallLayout(n: number, w: number, h: number): WallLayout {
  const width = fieldCoverWidth(n, w, h);
  const step = width * 1.17;
  const small = n < WALL_SMALL;
  const rows = Math.max(1, Math.round((h * 1.15) / (width * 1.755)));
  const cols = Math.max(1, small ? Math.ceil(n / rows) : Math.min(n, Math.round((w * 1.3) / step)));
  const gw = cols * step;
  const left = (w - gw) / 2;
  if (small) {
    const gh = Math.ceil(Math.max(1, n) / cols) * width * 1.5 * 1.17;
    return { width, cols, small, left, top: (h - gh) / 2 - 40, origin: null };
  }
  const cx = left + gridWidth(width, cols) / 2;
  const origin = COS * (h / 2 + 60) - SIN * cx;
  return { width, cols, small, left, top: h / 2 - origin, origin };
}

/** The centre of wall slot `i` on the screen before the drift, for a big wall (`origin` set); right-to-left fills columns from the right. */
export function wallSlotAt(at: WallLayout, i: number, w: number, rtl = false): { x: number; y: number } {
  const gap = at.width * 0.17;
  const gw = gridWidth(at.width, at.cols);
  const col = i % at.cols;
  const px = (rtl ? at.cols - 1 - col : col) * (at.width + gap) + at.width / 2;
  const py = Math.floor(i / at.cols) * (at.width * 1.5 + gap) + at.width * 0.75;
  const ox = gw / 2;
  const oy = at.origin ?? 0;
  const screenLeft = rtl ? w - at.left - gw : at.left;
  return { x: screenLeft + ox + (px - ox) * COS - (py - oy) * SIN, y: at.top + oy + (px - ox) * SIN + (py - oy) * COS };
}

export type WallView = { heroAt: number; shown: (slot: number) => boolean };

/** Where the hero goes on a wall of `n` covers, and which slots stay in view all through the drift (up to 0.9 x 0.5 cover widths up and
 * left). A small wall puts the hero near its middle; a big one in the slot nearest a third of the way across and about two and a half rows
 * down (between 30% and 45% of the height), below the title and inside the lit part of the mask. */
export function wallView(n: number, w: number, h: number, rtl = false): WallView {
  const drawn = Math.min(n, FIELD_DOM_MAX);
  const at = wallLayout(drawn, w, h);
  if (at.small) return { heroAt: Math.round(drawn * 0.45), shown: (slot) => slot >= 0 && slot < drawn };
  const cw = at.width;
  const shown = (slot: number) => {
    if (slot < 0 || slot >= drawn) return false;
    const { x, y } = wallSlotAt(at, slot, w, rtl);
    return x >= cw * 1.4 && x <= w - cw * 0.5 && y >= cw * 1.25 && y <= h - cw * 0.75;
  };
  const tx = rtl ? (w * 2) / 3 : w / 3;
  const ty = Math.min(h * 0.45, Math.max(h * 0.3, 2.5 * cw * 1.67));
  let heroAt = 0;
  let best = Infinity;
  for (let i = 0; i < drawn; i++) {
    const { x, y } = wallSlotAt(at, i, w, rtl);
    const d = (x - tx) ** 2 + (y - ty) ** 2;
    if (d < best) {
      best = d;
      heroAt = i;
    }
  }
  return { heroAt, shown };
}

export const inField = (covers: readonly FirstRunCoverLight[]): FirstRunCoverLight[] => covers.slice(0, FIELD_DOM_MAX);

/** A tiny library's shelf: tall for the most played, never shorter than 55% of it. */
export function shelfHeight(hours: number, top: number, tallest: number): number {
  if (top <= 0 || hours <= 0) return Math.round(tallest * 0.55);
  return Math.round(tallest * (0.55 + 0.45 * Math.min(1, hours / top)));
}

/** `n` grouped in threes with Rust's separator for the language, the way `i18n::group` writes it. */
export function grouped(n: number, separator: string): string {
  const digits = String(Math.abs(Math.round(n)));
  const out = digits.replace(/\B(?=(\d{3})+(?!\d))/g, separator);
  return n < 0 ? `-${out}` : out;
}
