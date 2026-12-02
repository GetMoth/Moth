const TABS_PX = 56;
const STRIP_PX = 52;
const STRIP_GAP_PX = 10;
const TOAST_GAP_PX = 12;

/** CSS length for the bottom edge of a toast or bulk bar that sits above the tabs and the Log strip at text scale `ts`. */
export function stripClearance(ts: number): string {
  const scale = Number.isFinite(ts) && ts > 0 ? ts : 1;
  return `calc(${(TABS_PX + STRIP_PX) * scale}px + ${STRIP_GAP_PX + TOAST_GAP_PX}px + env(safe-area-inset-bottom))`;
}
