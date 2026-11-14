import { num, t } from "../../i18n/t";
export type Slice = { index: number; share: number; start: number; end: number; mid: number; d: string; full: boolean };

const R = 50;
const point = (angle: number, r = R) => [50 + r * Math.sin(angle), 50 - r * Math.cos(angle)] as const;
const f = (n: number) => n.toFixed(3);

/** Slices of a pie that starts at 12 o'clock and runs clockwise. Zero and negative values are skipped; `index` points back into `values`. */
export function pieSlices(values: number[]): Slice[] {
  const total = values.reduce((sum, v) => sum + (v > 0 ? v : 0), 0);
  if (total <= 0) return [];
  const out: Slice[] = [];
  let at = 0;
  values.forEach((v, index) => {
    if (!(v > 0)) return;
    const share = v / total;
    const start = at * Math.PI * 2;
    const end = (at + share) * Math.PI * 2;
    at += share;
    const full = share >= 0.9999;
    const [x0, y0] = point(start);
    const [x1, y1] = point(end);
    const d = full
      ? `M50 0A50 50 0 1 1 50 100A50 50 0 1 1 50 0Z`
      : `M50 50L${f(x0)} ${f(y0)}A${R} ${R} 0 ${share > 0.5 ? 1 : 0} 1 ${f(x1)} ${f(y1)}Z`;
    out.push({ index, share, start, end, mid: (start + end) / 2, d, full });
  });
  return out;
}

/** Where a slice's label sits, in percent of the pie box. */
export function labelAt(mid: number, full: boolean): { x: number; y: number } {
  if (full) return { x: 50, y: 50 };
  const [x, y] = point(mid, R * 0.58);
  return { x, y };
}

/** A slice pulled out along its middle by `by` units of the 100-unit box. */
export function pullOut(mid: number, by: number): { x: number; y: number } {
  return { x: by * Math.sin(mid), y: -by * Math.cos(mid) };
}

/** "552h", "1,204.5h": one decimal at most, no trailing ".0". */
export function hoursText(hours: number): string {
  const r = Math.round(hours * 10) / 10;
  return t("{}h", num(r, { maximumFractionDigits: 1 }));
}
