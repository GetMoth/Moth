import { useLayoutEffect, useState, type RefObject } from "react";
import type { Box } from "./fieldLayout";

const same = (a: readonly Box[], b: readonly Box[]) =>
  a.length === b.length && a.every((x, i) => x.left === b[i]!.left && x.top === b[i]!.top && x.right === b[i]!.right && x.bottom === b[i]!.bottom && x.weight === b[i]!.weight);

/** The boxes of the `selector` elements next to `frame` (an element that fills the `w` x `h` window), in the page's own pixels, measured
 * again whenever one of them changes size; `on` says the frame is drawn. `weightOf` gives each box its `weight` (keep it a stable function). */
export function useBoxesOver(frame: RefObject<HTMLElement | null>, selector: string, w: number, h: number, on = true, weightOf?: (el: HTMLElement) => number): readonly Box[] {
  const [boxes, setBoxes] = useState<readonly Box[]>([]);
  useLayoutEffect(() => {
    const el = frame.current;
    const root = el?.parentElement;
    if (!on || !el || !root) return;
    const targets = [...root.querySelectorAll<HTMLElement>(selector)];
    const read = () => {
      const f = el.getBoundingClientRect();
      if (!f.width || !f.height) return;
      const kx = w / f.width;
      const ky = h / f.height;
      const next = targets.map((t) => {
        const r = t.getBoundingClientRect();
        const box: Box = { left: Math.round((r.left - f.left) * kx), top: Math.round((r.top - f.top) * ky), right: Math.round((r.right - f.left) * kx), bottom: Math.round((r.bottom - f.top) * ky) };
        const weight = weightOf?.(t);
        return weight === undefined || weight === 1 ? box : { ...box, weight };
      });
      setBoxes((prev) => (same(prev, next) ? prev : next));
    };
    read();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(read);
    for (const t of [el, ...targets]) ro.observe(t);
    return () => ro.disconnect();
  }, [frame, selector, w, h, on, weightOf]);
  return boxes;
}
