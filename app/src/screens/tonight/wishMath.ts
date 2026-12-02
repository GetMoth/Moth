import type { CSSProperties } from "react";
import type { RadarItem } from "../../bindings/RadarItem";

export const DAY = 86_400_000;
export const at = (d: string) => Date.parse(`${d}T00:00:00Z`);
export const money = (n: number) => `€${n.toFixed(2)}`;

/** How strongly a price shows on the theme's own gradient: 100 is the full highlight (lowest ever), 0 a quiet text colour (full price). */
export const strengthStyle = (strength: number): CSSProperties => ({ "--deal-p": `${strength}%` }) as CSSProperties;

export function whenColour(item: RadarItem): string {
  if (item.out) return "var(--k-c3aeff, #c3aeff)";
  return item.days_until <= 30 ? "var(--color-accent-2-200)" : "var(--color-neutral-400)";
}
