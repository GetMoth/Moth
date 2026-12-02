const AMBER = "var(--rw-amber, 255,179,71)";
const GOLD = "var(--rw-gold, 255,208,140)";
const VIOLET = "var(--rw-violet, 143,107,255)";
const LAVENDER = "var(--rw-lavender, 195,174,255)";
const PINK = "var(--rw-pink, 231,166,216)";
const TEAL = "var(--rw-teal, 127,212,196)";

type Glow = { rgb: string; alpha: string; at: string; size?: string };

const layer = ({ rgb, alpha, at, size = "75% 65%" }: Glow) => `radial-gradient(${size} at ${at},rgba(${rgb},${alpha}),transparent 70%)`;
const lit = (rgb: string, at: string, alpha = ".30", size?: string): Glow => ({ rgb, alpha, at, size });
const corner = (at = "100% 100%", rgb = VIOLET, alpha = ".18"): Glow => ({ rgb, alpha, at, size: "60% 60%" });

/** Chapter 1..17 in the order Rewind v4 plays them: the chapter's own glow from one corner, and the faint violet corner the frames keep opposite it. */
const CHAPTERS: Glow[][] = [
  [lit(AMBER, "50% 35%", ".28", "90% 60%"), corner()],
  [lit(AMBER, "75% 30%"), corner()],
  [lit(PINK, "50% 0%"), corner()],
  [lit(LAVENDER, "50% 0%"), corner()],
  [lit(AMBER, "80% 20%"), corner()],
  [lit(LAVENDER, "20% 30%", ".26"), corner()],
  [lit(GOLD, "20% 10%"), corner()],
  [lit(AMBER, "28% 60%", ".18", "55% 65%"), corner("100% 0%", VIOLET, ".20")],
  [lit(TEAL, "85% 62%", ".18", "45% 55%"), corner("0% 40%", LAVENDER, ".14")],
  [lit(TEAL, "20% 0%"), corner()],
  [lit(GOLD, "80% 30%", ".26"), corner()],
  [lit(TEAL, "18% 62%", ".22", "60% 70%"), corner("100% 0%")],
  [lit(AMBER, "30% 34%", ".22", "60% 55%"), corner("100% 100%", VIOLET, ".20")],
  [lit(TEAL, "18% 55%", ".24", "60% 70%"), corner()],
  [lit(VIOLET, "70% 0%"), corner("0% 100%", AMBER, ".14")],
  [lit(PINK, "50% 0%"), corner()],
  [lit(AMBER, "80% 20%"), corner()],
];

const BACKGROUNDS = CHAPTERS.map((glows) => glows.map(layer).join(","));

export const REWIND_CHAPTERS = BACKGROUNDS.length;

/** The glow layers for a chapter (1-17); the dark ground #0b0a12 is the layer's own background. */
export function rewindBackground(chapter: number): string {
  return BACKGROUNDS[Math.min(BACKGROUNDS.length, Math.max(1, chapter)) - 1]!;
}
