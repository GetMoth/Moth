import type { Point } from "../../bindings/Point";

const W = 600;
const H = 200;
const PAD = 5;
const CENTRE = 130;
const INNER = 46;
const REACH = 76;

const at = (r: number, a: number) => `${(CENTRE + r * Math.cos(a)).toFixed(1)},${(CENTRE + r * Math.sin(a)).toFixed(1)}`;

/** A chart's 0-1 points as an SVG line in the 600 x 200 box (y grows downward). */
export function linePath(points: Point[]): string {
  return points.length ? "M" + points.map((p) => `${(p.x * W).toFixed(1)},${(H - p.y * (H - PAD)).toFixed(1)}`).join(" L") : "";
}

export function areaPath(points: Point[]): string {
  return points.length ? `${linePath(points)} L${W},${H} L0,${H} Z` : "";
}

/** One wedge of the 24-hour clock: hour 0 at the top, length from the hour's 0-1 fraction. */
export function wedgePath(hour: number, fraction: number): string {
  const a0 = (hour / 24) * Math.PI * 2 - Math.PI / 2 + 0.02;
  const a1 = ((hour + 1) / 24) * Math.PI * 2 - Math.PI / 2 - 0.02;
  const r1 = INNER + 2 + fraction * REACH;
  return `M${at(INNER, a0)} L${at(r1, a0)} A${r1.toFixed(1)} ${r1.toFixed(1)} 0 0 1 ${at(r1, a1)} L${at(INNER, a1)} A${INNER} ${INNER} 0 0 0 ${at(INNER, a0)} Z`;
}

/** Where the 00, 06, 12 and 18 labels sit around the clock. */
export const CLOCK_TICKS = [0, 6, 12, 18].map((h) => {
  const a = (h / 24) * Math.PI * 2 - Math.PI / 2;
  return { label: String(h).padStart(2, "0"), x: +(CENTRE + 132 * Math.cos(a)).toFixed(1), y: +(CENTRE + 132 * Math.sin(a)).toFixed(1) };
});
