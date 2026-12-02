/** The smallest scale a TV chapter is shrunk to; below it the chapter scrolls rather than turning to dust. */
export const FIT_MIN = 0.72;
const PASSES = 4;

/** How tall a chapter's flow content wants to be, in layout pixels, bottom padding included. */
export function neededHeight(root: HTMLElement): number {
  let top = Infinity;
  let bottom = 0;
  for (const child of Array.from(root.children) as HTMLElement[]) {
    if (getComputedStyle(child).position === "absolute") continue;
    top = Math.min(top, child.offsetTop);
    bottom = Math.max(bottom, child.offsetTop + child.offsetHeight);
  }
  const style = getComputedStyle(root);
  const pad = parseFloat(style.paddingTop || "0");
  const padBottom = parseFloat(style.paddingBottom || "0");
  return Math.max(bottom + padBottom, pad + (bottom - Math.min(top, pad)) + padBottom);
}

/** The layout height to give content that wants `need` inside `room`: at least `room`, at most room / FIT_MIN. */
export function layoutHeight(room: number, need: number): number {
  return Math.min(room / FIT_MIN, Math.max(room, need));
}

/**
 * Shrinks a chapter root on a TV until its content fits the safe area: the root is laid out in a box 1/s larger and
 * scaled by s, so flex children get the room they need. The 96 px safe margin is kept by growing the padding var.
 * Returns the scale.
 */
export function fitChapter(root: HTMLElement, room: number): number {
  const apply = (s: number) => {
    root.style.transformOrigin = "0 0";
    root.style.width = `${100 / s}%`;
    root.style.height = `${100 / s}%`;
    root.style.transform = s === 1 ? "" : `scale(${s})`;
    root.style.setProperty("--rw-safe", `calc(96px / var(--ui-zoom, 1) / ${s})`);
  };
  let height = room;
  for (let pass = 0; pass < PASSES; pass++) {
    apply(room / height);
    const next = layoutHeight(room, neededHeight(root));
    if (next <= height + 1) break;
    height = next;
  }
  const scale = room / height;
  apply(scale);
  return scale;
}
