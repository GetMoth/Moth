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
