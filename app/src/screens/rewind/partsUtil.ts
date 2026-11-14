import type { CSSProperties } from "react";

/** Entrance delay in seconds, read by the `.rw-rise` family as `animation-delay`. */
export const delay = (seconds: number): CSSProperties => ({ "--d": `${seconds.toFixed(2)}s` }) as CSSProperties;


/** "97% of your hours on PC" splits into the figure and what follows it. */
export function splitHeadline(headline: string): [string, string] {
  const at = headline.indexOf(" ");
  return at < 0 ? [headline, ""] : [headline.slice(0, at), headline.slice(at + 1)];
}

export type LabelParts = { value: number; decimals: number; unit: string };

/** "85.3h" splits into the figure to count up (85.3, one decimal) and what trails it ("h"). Null when the label has no leading number. */
export function splitLabel(label: string): LabelParts | null {
  const m = /^\s*(\d[\d,]*(?:\.(\d+))?)(.*)$/s.exec(label);
  if (!m) return null;
  return { value: Number(m[1]!.replace(/,/g, "")), decimals: m[2]?.length ?? 0, unit: m[3]! };
}

/** How many glyphs the figure takes, for fitting a hero number to its column. */
export const glyphs = (text: string) => Math.max(1, text.length);
