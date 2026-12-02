import { useEffect, useState } from "react";

export const FIRST_CHUNK = 48;
export const NEXT_CHUNK = 32;

type Idle = (cb: () => void) => () => void;

const whenIdle: Idle = (cb) => {
  if (typeof requestIdleCallback === "function") {
    const id = requestIdleCallback(cb, { timeout: 120 });
    return () => cancelIdleCallback(id);
  }
  const id = setTimeout(cb, 16);
  return () => clearTimeout(id);
};

/**
 * The first `first` items at once and the rest a chunk at a time while the browser is idle, so a 1000-tile list paints after
 * the cost of 48 tiles and never blocks one long task. The count only grows (a filter that narrows then widens the list does
 * not rebuild what is already there) and drops back to `first` only when the list becomes shorter than what is mounted.
 */
export function useProgressive<T>(items: ReadonlyArray<T>, first = FIRST_CHUNK, step = NEXT_CHUNK, schedule: Idle = whenIdle): ReadonlyArray<T> {
  const [count, setCount] = useState(first);
  const total = items.length;
  if (count > Math.max(first, total)) setCount(Math.max(first, total));
  useEffect(() => {
    if (count >= total) return;
    return schedule(() => setCount((c) => Math.min(c + step, total)));
  }, [count, total, step, schedule]);
  return count >= total ? items : items.slice(0, count);
}
