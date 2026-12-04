import { useLayoutEffect, useRef } from "react";
import { prefersReducedMotion } from "./useReducedMotion";

/** Rewind v4: hero numbers count up over 2.2 s. */
export const COUNT_UP_MS = 2200;

export type CountUpProps = {
  to: number;
  dur?: number;
  format?: (n: number) => string;
  replayKey?: number | string;
  /** A target that keeps changing (an import still arriving) moves on from the number shown instead of starting again from 0. */
  live?: boolean;
};

export function CountUp({ to, dur = 1500, format = String, replayKey, live = false }: CountUpProps) {
  const ref = useRef<HTMLSpanElement>(null);
  const shown = useRef(0);

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    if (prefersReducedMotion()) {
      shown.current = to;
      el.textContent = format(to);
      return;
    }
    const from = live ? shown.current : 0;
    el.textContent = format(from);
    const t0 = performance.now();
    let raf = 0;
    const step = (t: number) => {
      const k = Math.min(1, Math.max(0, (t - t0) / dur));
      shown.current = Math.round(from + (to - from) * (1 - Math.pow(1 - k, 3)));
      el.textContent = format(shown.current);
      if (k < 1) raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    const fin = setTimeout(() => {
      shown.current = to;
      el.textContent = format(to);
    }, dur + 150);
    return () => {
      cancelAnimationFrame(raf);
      clearTimeout(fin);
    };
  }, [to, dur, format, replayKey, live]);

  return <span ref={ref} />;
}
