import { useLayoutEffect, useRef, type RefObject } from "react";

const FLIP_MS = 240;

/** Slides keyed children (`data-flip`) from their old place to the new one when a list reorders; off while dragging and under reduced motion. */
export function useFlipList(ref: RefObject<HTMLElement | null>) {
  const last = useRef<Map<string, DOMRect>>(new Map());
  useLayoutEffect(() => {
    const root = ref.current;
    if (!root) return;
    const items = [...root.querySelectorAll<HTMLElement>("[data-flip]")];
    const origin = root.getBoundingClientRect();
    const next = new Map(items.map((el) => {
      const r = el.getBoundingClientRect();
      return [el.dataset.flip ?? "", new DOMRect(r.left - origin.left, r.top - origin.top, r.width, r.height)] as const;
    }));
    const before = last.current;
    last.current = next;
    const reduced = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    if (reduced || items.some((el) => el.dataset.dragging === "true")) return;
    for (const el of items) {
      const was = before.get(el.dataset.flip ?? "");
      const now = next.get(el.dataset.flip ?? "");
      if (!was || !now) continue;
      const dx = was.left - now.left;
      const dy = was.top - now.top;
      if (Math.abs(dx) < 1 && Math.abs(dy) < 1) continue;
      el.animate?.([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: "none" }], { duration: FLIP_MS, easing: "cubic-bezier(.2,.7,.2,1)" });
    }
  });
}
