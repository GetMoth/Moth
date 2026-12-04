import { num } from "../../i18n/t";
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

/** Covers that kept their place: `placed` (appids, in order) first, then covers new to the wall in the same stable scatter, so a cover never
 * moves once it is on the wall. The first fill is `arrange`d, with the hero at `heroAt`. */
export function placeStable(placed: readonly string[], covers: readonly FirstRunCoverLight[], heroAt = 0): FirstRunCoverLight[] {
  if (placed.length === 0) return arrange(covers, heroAt);
  const byId = new Map(covers.map((c) => [c.appid, c]));
  const known = new Set(placed);
  const kept = placed.flatMap((id) => byId.get(id) ?? []);
  const fresh = covers.filter((c) => !known.has(c.appid)).sort((a, b) => hash(a.appid) - hash(b.appid));
  return [...kept, ...fresh];
}

/** Below this many covers the wall is a centred grid of large covers rather than the tilted field. */
export const WALL_SMALL = 30;

/** Cover width that fills the tilted field over a `w` x `h` window with `n` covers: 92px for a big library, up to 220px (250px below `WALL_SMALL`). */
export function fieldCoverWidth(n: number, w: number, h: number): number {
  const area = w * 1.3 * (h * 1.35);
  return Math.round(Math.max(92, Math.min(n < WALL_SMALL ? 250 : 220, Math.sqrt(area / (Math.max(1, n) * 2.05)))));
}

export type WallLayout = { width: number; cols: number; small: boolean; left: number; top: number };

/** Where the wall sits: covers `width` wide in `cols` columns, centred on the window for a small library, from the top-left corner otherwise. */
export function wallLayout(n: number, w: number, h: number): WallLayout {
  const width = fieldCoverWidth(n, w, h);
  const step = width * 1.17;
  const small = n < WALL_SMALL;
  const rows = Math.max(1, Math.round((h * 1.15) / (width * 1.755)));
  const cols = Math.max(1, small ? Math.ceil(n / rows) : Math.min(n, Math.round((w * 1.3) / step)));
  const gw = cols * step;
  const gh = Math.ceil(Math.max(1, n) / cols) * width * 1.5 * 1.17;
  return { width, cols, small, left: (w - gw) / 2, top: small ? (h - gh) / 2 - 40 : Math.min(-60, (h - gh) / 2 - 30) };
}

/** The most covers the field puts in the page: about 150 are in view on a 1440 window and about 230 on a 1920 TV, so a 600-cover sample is never drawn whole. */
export const FIELD_DOM_MAX = 260;

export const inField = (covers: readonly FirstRunCoverLight[]): FirstRunCoverLight[] => covers.slice(0, FIELD_DOM_MAX);

/** A tiny library's shelf: tall for the most played, never shorter than 55% of it. */
export function shelfHeight(hours: number, top: number, tallest: number): number {
  if (top <= 0 || hours <= 0) return Math.round(tallest * 0.55);
  return Math.round(tallest * (0.55 + 0.45 * Math.min(1, hours / top)));
}

export const withCommas = (n: number): string => num(n);

export type Counter = { to: number | null; suffix: string; label: string };

/** "1,250 games, each counted once" counts up its number and keeps the words; anything else is shown as written. */
export function parseCounter(text: string): Counter {
  const m = /^(\d[\d,]*)(h?)\s*(.*)$/s.exec(text);
  if (!m) return { to: null, suffix: "", label: text };
  return { to: Number((m[1] ?? "").replaceAll(",", "")), suffix: m[2] ?? "", label: m[3] ?? "" };
}
