import type { KeyboardEvent } from "react";

/** Arrow keys move between the buttons of a rail or tab list, which is a single tab stop. */
export function railKeys(e: KeyboardEvent<HTMLElement>, vertical = false) {
  const sideways = !vertical;
  const step = e.key === "ArrowDown" || (sideways && e.key === "ArrowRight") ? 1 : e.key === "ArrowUp" || (sideways && e.key === "ArrowLeft") ? -1 : 0;
  if (!step) return;
  e.preventDefault();
  const keys = Array.from(e.currentTarget.querySelectorAll<HTMLButtonElement>("button"));
  const at = keys.indexOf(document.activeElement as HTMLButtonElement);
  keys[Math.min(keys.length - 1, Math.max(0, at + step))]?.focus();
}

/** A rail laid out top to bottom: only Up and Down move inside it, so Left and Right still leave it. */
export const verticalRailKeys = (e: KeyboardEvent<HTMLElement>) => railKeys(e, true);
