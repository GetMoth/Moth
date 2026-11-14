import type { KeyboardEvent, RefObject } from "react";
import { usePadAction } from "./usePadAction";

const ITEMS = "[data-line-item]:not(:disabled):not([aria-disabled='true'])";

/** Steps focus along a row (`x`) or a list (`y`) of `[data-line-item]` stops in DOM order while focus is inside `root`. It stops at the ends instead of leaving, so a press never jumps to something far off. */
export function useLineNav(root: RefObject<HTMLElement | null>, axis: "x" | "y", enabled = true) {
  const step = (d: 1 | -1) => () => {
    const el = root.current;
    const active = document.activeElement;
    if (!el || !active || !el.contains(active)) return false;
    const items = Array.from(el.querySelectorAll<HTMLElement>(ITEMS));
    const at = items.findIndex((i) => i === active || i.contains(active));
    if (at < 0) return false;
    items[Math.min(items.length - 1, Math.max(0, at + d))]?.focus();
    return true;
  };
  const opts = { enabled, overLayers: true };
  usePadAction(axis === "x" ? "pad-left" : "pad-up", step(-1), opts);
  usePadAction(axis === "x" ? "pad-right" : "pad-down", step(1), opts);
}

/** Up, Down, Home and End for a keyboard in a `y` list, where the controller's line nav does not reach a desktop keyboard. */
export function listKeys(e: KeyboardEvent<HTMLElement>) {
  const items = Array.from(e.currentTarget.querySelectorAll<HTMLElement>(ITEMS));
  const at = items.findIndex((i) => i === document.activeElement);
  const to = e.key === "ArrowDown" ? at + 1 : e.key === "ArrowUp" ? at - 1 : e.key === "Home" ? 0 : e.key === "End" ? items.length - 1 : null;
  if (to === null || items.length === 0) return false;
  e.preventDefault();
  items[Math.min(items.length - 1, Math.max(0, to))]?.focus();
  return true;
}
