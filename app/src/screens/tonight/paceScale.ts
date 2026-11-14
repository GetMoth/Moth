export const STEPS = 1000;
const MID_HOURS = 20;
export const KEY_STEPS: Record<string, number> = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1, PageUp: 5, PageDown: -5 };

export type Range = { min: number; max: number };

export const midOf = ({ min, max }: Range) => (max > MID_HOURS && min < MID_HOURS ? MID_HOURS : null);

export function paceAt(hours: number, range: Range): number {
  const h = Math.max(range.min, Math.min(range.max, hours));
  const mid = midOf(range);
  if (mid === null) return (h - range.min) / Math.max(1, range.max - range.min);
  return h <= mid ? ((h - range.min) / (mid - range.min)) * 0.5 : 0.5 + ((h - mid) / (range.max - mid)) * 0.5;
}

export function paceFrom(at: number, range: Range): number {
  const mid = midOf(range);
  const hours = mid === null ? range.min + at * (range.max - range.min) : at <= 0.5 ? range.min + (at / 0.5) * (mid - range.min) : mid + ((at - 0.5) / 0.5) * (range.max - mid);
  return Math.max(range.min, Math.min(range.max, Math.round(hours)));
}
