import { t } from "../../../i18n/t";
import { themeSpec } from "../../../themes";
export type Look = "dusk" | "ember" | "aurora";
export type Shape = "story" | "square" | "wide";

export type Stop = readonly [colour: string, at: number];

export type Theme = {
  base: string;
  border: readonly Stop[];
  glowA: string;
  glowB: string;
  text: readonly Stop[];
  shadow: string;
  swatch: string;
};

export const THEMES: Record<Look, Theme> = {
  dusk: {
    base: "#12101d",
    border: [["#ffd08c", 0], ["#e7a6d8", 0.4], ["#c3aeff", 0.7], ["#8f6bff", 1]],
    glowA: "rgba(231,166,216,.34)",
    glowB: "rgba(143,107,255,.45)",
    text: [["#fff7fd", 0], ["#e7a6d8", 0.45], ["#c3aeff", 1]],
    shadow: "0 40px 100px -30px rgba(143,107,255,.85)",
    swatch: "linear-gradient(140deg,#e7a6d8,#8f6bff)",
  },
  ember: {
    base: "#140f0c",
    border: [["#fffaf0", 0], ["#ffd08c", 0.3], ["#ffb347", 0.6], ["#e0602a", 1]],
    glowA: "rgba(255,179,71,.38)",
    glowB: "rgba(224,96,42,.35)",
    text: [["#fffaf0", 0], ["#ffd08c", 0.4], ["#ffb347", 1]],
    shadow: "0 40px 100px -30px rgba(255,179,71,.75)",
    swatch: "linear-gradient(140deg,#ffd08c,#e0602a)",
  },
  aurora: {
    base: "#0c1317",
    border: [["#d6fff6", 0], ["#7fd4c4", 0.35], ["#8fb3ff", 0.7], ["#c3aeff", 1]],
    glowA: "rgba(127,212,196,.32)",
    glowB: "rgba(143,179,255,.38)",
    text: [["#effffb", 0], ["#7fd4c4", 0.45], ["#8fb3ff", 1]],
    shadow: "0 40px 100px -30px rgba(127,212,196,.6)",
    swatch: "linear-gradient(140deg,#7fd4c4,#8fb3ff)",
  },
};


/** Ink for the card's text on its own ground: main, secondary, quiet, the rule line and the footer's accent. */
export type Ink = { text: string; dim: string; faint: string; line: string; accent: string };

export type Deco = "lamp" | "none";

/** The card as each app theme draws it: three looks in that theme's colours, its ink, corner radius and effect. */
export type CardStyle = { looks: Record<Look, Theme>; ink: Ink; radius: number; deco: Deco; mark: readonly Stop[] };

export const CARD_STYLES: Record<string, CardStyle> = {
  night: {
    looks: THEMES,
    ink: { text: "#eeeaf7", dim: "#c9c4da", faint: "#a59fbc", line: "rgba(238,234,247,.14)", accent: "#ffd08c" },
    radius: 24,
    deco: "lamp",
    mark: [["#fff1d6", 0], ["#ffd08c", 0.2], ["#ffb347", 0.58], ["#d9581f", 1]],
  },
};

/** A theme's own card: built in, or from its unlocked pack, else Night's. A pack's card has no drawn effect. */
export function cardStyle(theme: string): CardStyle {
  const own = CARD_STYLES[theme];
  if (own) return own;
  const card = themeSpec(theme).card;
  return card ? { ...card, deco: "none" } : CARD_STYLES.night!;
}

export const isLook = (k: string): k is Look => k in THEMES;
export const isShape = (k: string): k is Shape => k in SHAPE_SPECS;

export type ShapeSpec = {
  /** Card width in CSS px, and width / height. */
  width: number;
  ratio: number;
  /** Share of the card the cover mosaic takes. */
  mosaic: number;
  /** Stats shown under the lead. */
  stats: number;
  /** PNG width in pixels; a Story is 1080 x 1920. */
  png: number;
};

export const SHAPE_SPECS: Record<Shape, ShapeSpec> = {
  story: { width: 300, ratio: 9 / 16, mosaic: 0.36, stats: 6, png: 1080 },
  square: { width: 420, ratio: 1, mosaic: 0.3, stats: 3, png: 1080 },
  wide: { width: 580, ratio: 1200 / 630, mosaic: 0.46, stats: 3, png: 1200 },
};

/** How many stats the card shows: as many as the shape holds, in full rows (six as 3x2, four or five as 2x2) so no row has a gap. */
export function shownStats(count: number, shape: Shape): number {
  const n = Math.min(count, SHAPE_SPECS[shape].stats);
  return n >= 6 ? 6 : n >= 4 ? 4 : n;
}

/** Columns of the stats grid: two for a 2x2 block, else three. */
export const statColumns = (shown: number) => (shown === 4 ? 2 : 3);

export const NARROW_PX = 520;
export const PHONE_QUERY = "(max-width: 719px)";

/** The three sizes the card is saved at (README 4, "For"): Story, Post and Wide, which is also the link preview. */
export const shapeLabels = (): Record<Shape, { name: string; size: string }> => ({
  story: { name: t("Story"), size: "1080×1920" },
  square: { name: t("Post"), size: "1080×1080" },
  wide: { name: t("Wide"), size: "1200×630" },
});

const LEAD_SIZES: Record<string, number> = { hours: 64, finished: 64, days: 64, game: 30, title: 30, type: 34 };

/** Font size of the big lead: hours and finishes shrink on Wide, and Post scales .62x on narrow screens; Story and Wide never do (Wide shrinks as a whole). */
export function leadSize(lead: string, shape: Shape, narrow: boolean): number {
  const base = LEAD_SIZES[lead] ?? 64;
  const wide = shape === "wide" && (lead === "hours" || lead === "finished") ? 56 : base;
  return Math.round(wide * (narrow && shape === "square" ? 0.62 : 1));
}

export const stopsCss = (stops: readonly Stop[]) => stops.map(([c, at]) => `${c} ${(at * 100).toFixed(0)}%`).join(",");

export function cardBackground(theme: Theme): string {
  return `radial-gradient(90% 60% at 0% 0%,${theme.glowA},transparent 60%),radial-gradient(80% 60% at 100% 100%,${theme.glowB},transparent 60%)`;
}
