import { t } from "../../../i18n/t";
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

export type Deco = "lamp" | "horizon" | "frost" | "hearts" | "garland";

/** The card as each app theme draws it: three looks in that theme's colours, its ink, corner radius and effect. */
export type CardStyle = { looks: Record<Look, Theme>; ink: Ink; radius: number; deco: Deco; mark: readonly Stop[] };

const look = (base: string, border: Stop[], glowA: string, glowB: string, text: Stop[], glow: string): Theme => ({
  base,
  border,
  glowA,
  glowB,
  text,
  shadow: `0 40px 100px -30px ${glow}`,
  swatch: `linear-gradient(140deg,${border[0]![0]},${border[border.length - 1]![0]})`,
});

export const CARD_STYLES: Record<string, CardStyle> = {
  night: {
    looks: THEMES,
    ink: { text: "#eeeaf7", dim: "#c9c4da", faint: "#a59fbc", line: "rgba(238,234,247,.14)", accent: "#ffd08c" },
    radius: 24,
    deco: "lamp",
    mark: [["#fff1d6", 0], ["#ffd08c", 0.2], ["#ffb347", 0.58], ["#d9581f", 1]],
  },
  void: {
    looks: {
      dusk: look("#000000", [["#f2f2f6", 0], ["#8a8a94", 0.5], ["#2a2a30", 1]], "rgba(200,200,210,.10)", "rgba(200,200,210,.06)", [["#ffffff", 0], ["#c4c4cc", 0.6], ["#8a8a94", 1]], "rgba(200,200,210,.3)"),
      ember: look("#000000", [["#ff7a8c", 0], ["#d61f3a", 0.5], ["#5a0a14", 1]], "rgba(214,31,58,.16)", "rgba(214,31,58,.34)", [["#fff0f2", 0], ["#ff7a8c", 0.5], ["#d61f3a", 1]], "rgba(214,31,58,.6)"),
      aurora: look("#0b0b0e", [["#ffffff", 0], ["#ffffff", 1]], "rgba(242,242,246,.14)", "rgba(242,242,246,.08)", [["#ffffff", 0], ["#e6e6ea", 1]], "rgba(242,242,246,.45)"),
    },
    ink: { text: "#f2f2f6", dim: "#b0b0b8", faint: "#8a8a94", line: "rgba(242,242,246,.14)", accent: "#d61f3a" },
    radius: 2,
    deco: "horizon",
    mark: [["#ffd0d6", 0], ["#ff7a8c", 0.3], ["#d61f3a", 0.65], ["#5a0a14", 1]],
  },
  arctic: {
    looks: {
      dusk: look("#f2f8ff", [["#1f5fd6", 0], ["#3cc3e6", 0.5], ["#6a4fd8", 1]], "rgba(60,195,230,.25)", "rgba(106,79,216,.2)", [["#0a1b3d", 0], ["#3a35b8", 0.45], ["#1f5fd6", 1]], "rgba(31,95,214,.5)"),
      ember: look("#fbf7ff", [["#c9bdf5", 0], ["#a587ff", 0.5], ["#5b3fd0", 1]], "rgba(165,135,255,.28)", "rgba(31,95,214,.18)", [["#0a1b3d", 0], ["#5b3fd0", 0.5], ["#6a4fd8", 1]], "rgba(106,79,216,.5)"),
      aurora: look("#f0fbf8", [["#0b7a64", 0], ["#5fe0c0", 0.4], ["#3cc3e6", 0.7], ["#1f5fd6", 1]], "rgba(95,224,192,.3)", "rgba(60,195,230,.25)", [["#0a1b3d", 0], ["#0b7a64", 0.5], ["#0e7c9c", 1]], "rgba(11,122,100,.45)"),
    },
    ink: { text: "#0a1b3d", dim: "#3c5468", faint: "#566e82", line: "rgba(10,27,61,.14)", accent: "#1f5fd6" },
    radius: 24,
    deco: "frost",
    mark: [["#d6e3fb", 0], ["#7fa8f0", 0.3], ["#1f5fd6", 0.65], ["#163c93", 1]],
  },
  sweetheart: {
    looks: {
      dusk: look("#ffe6f2", [["#ff6fb0", 0], ["#c4125f", 0.5], ["#b0318c", 1]], "rgba(255,111,176,.3)", "rgba(176,49,140,.25)", [["#4a0b2e", 0], ["#9e0e66", 0.45], ["#c4125f", 1]], "rgba(196,18,95,.5)"),
      ember: look("#fff0ea", [["#ff9a7a", 0], ["#e0457b", 0.5], ["#c4125f", 1]], "rgba(255,154,122,.35)", "rgba(224,69,123,.25)", [["#4a0b2e", 0], ["#c4125f", 0.55], ["#b8361e", 1]], "rgba(224,69,123,.5)"),
      aurora: look("#f8ecff", [["#d9c2ff", 0], ["#b0318c", 0.5], ["#ff6fb0", 1]], "rgba(180,140,255,.3)", "rgba(255,111,176,.25)", [["#3a0b46", 0], ["#7e2fd0", 0.5], ["#b0318c", 1]], "rgba(176,49,140,.5)"),
    },
    ink: { text: "#4a0b2e", dim: "#7a2c56", faint: "#8a3f66", line: "rgba(74,11,46,.14)", accent: "#c4125f" },
    radius: 36,
    deco: "hearts",
    mark: [["#ffd6ea", 0], ["#ff8cc6", 0.3], ["#c4125f", 0.65], ["#8e0f50", 1]],
  },
  christmas: {
    looks: {
      dusk: look("#0a1511", [["#f5d88e", 0], ["#e8b54a", 0.5], ["#3fae6a", 1]], "rgba(63,174,106,.24)", "rgba(196,34,58,.2)", [["#f4efe6", 0], ["#f5d88e", 0.5], ["#ff9aa6", 1]], "rgba(63,174,106,.45)"),
      ember: look("#2a0a12", [["#f5d88e", 0], ["#e8b54a", 0.5], ["#c4223a", 1]], "rgba(217,52,76,.3)", "rgba(232,181,74,.18)", [["#f4efe6", 0], ["#f5d88e", 0.5], ["#ffb3bc", 1]], "rgba(196,34,58,.55)"),
      aurora: look("#0e1d26", [["#ffffff", 0], ["#c9dbe6", 0.45], ["#ff5a6e", 1]], "rgba(223,232,238,.16)", "rgba(255,90,110,.14)", [["#ffffff", 0], ["#dfe8ee", 0.5], ["#a9bcc8", 1]], "rgba(169,188,200,.4)"),
    },
    ink: { text: "#f4efe6", dim: "#cfd8d2", faint: "#a9bcc8", line: "rgba(244,239,230,.16)", accent: "#f5d88e" },
    radius: 6,
    deco: "garland",
    mark: [["#f5d88e", 0], ["#e8b54a", 0.3], ["#d9344c", 0.65], ["#a3182f", 1]],
  },
};

export const cardStyle = (theme: string): CardStyle => CARD_STYLES[theme] ?? CARD_STYLES.night!;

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
  wide: { width: 580, ratio: 1200 / 630, mosaic: 0.4, stats: 3, png: 1200 },
};

export const NARROW_PX = 520;
export const PHONE_QUERY = "(max-width: 719px)";

/** The three sizes the card is saved at (README 4, "For"): Story, Post and Wide, which is also the link preview. */
export const shapeLabels = (): Record<Shape, { name: string; size: string }> => ({
  story: { name: t("Story"), size: "1080×1920" },
  square: { name: t("Post"), size: "1080×1080" },
  wide: { name: t("Wide"), size: "1200×630" },
});

const LEAD_SIZES: Record<string, number> = { hours: 64, finished: 64, days: 64, game: 30, title: 30, type: 34 };

/** Font size of the big lead: hours and finishes shrink on Wide, everything scales .62x on narrow screens (not Story). */
export function leadSize(lead: string, shape: Shape, narrow: boolean): number {
  const base = LEAD_SIZES[lead] ?? 64;
  const wide = shape === "wide" && (lead === "hours" || lead === "finished") ? 56 : base;
  return Math.round(wide * (narrow && shape !== "story" ? 0.62 : 1));
}

export const stopsCss = (stops: readonly Stop[]) => stops.map(([c, at]) => `${c} ${(at * 100).toFixed(0)}%`).join(",");

export function cardBackground(theme: Theme): string {
  return `radial-gradient(90% 60% at 0% 0%,${theme.glowA},transparent 60%),radial-gradient(80% 60% at 100% 100%,${theme.glowB},transparent 60%)`;
}
