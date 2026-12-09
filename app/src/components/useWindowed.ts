import { useCallback, useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type RefObject } from "react";
import { useProgressive } from "./useProgressive";

export type RowWindow = { start: number; end: number };

const NONE: ReadonlyArray<never> = [];

/**
 * Windowing starts above this many items. Below it everything mounts (progressively), which scrolls a little better: measured
 * at 200 games, all mounted 60 fps against 55 windowed; at 400 about even; at 1000, 13-15 against 46-52.
 */
export const WINDOW_FROM = 300;

/**
 * Which rows of a page-scrolled grid to mount: the ones on screen plus one screen above and below, so a key or a D-pad press
 * always finds the next row in the DOM. `top` is the grid's top relative to the viewport; `keep` is a row that must stay
 * mounted (the one holding keyboard focus), which stretches the window to reach it.
 */
export function rowWindow(rows: number, rowH: number, top: number, viewport: number, keep: number | null = null): RowWindow {
  if (rows <= 0 || rowH <= 0) return { start: 0, end: rows };
  const screen = Math.max(1, Math.ceil(viewport / rowH));
  const first = Math.floor(-top / rowH);
  const last = Math.ceil((viewport - top) / rowH);
  let start = Math.max(0, Math.min(rows, first - screen));
  let end = Math.max(start, Math.min(rows, last + screen));
  // Never fewer than a screen of rows: a grid still below the fold (shelves above it) keeps its first rows for the D-pad to reach.
  end = Math.min(rows, Math.max(end, start + screen));
  start = Math.max(0, Math.min(start, end - screen));
  if (keep !== null && keep >= 0 && keep < rows) {
    start = Math.min(start, keep);
    end = Math.max(end, keep + 1);
  }
  return { start, end };
}

type Geometry = { cols: number; rowH: number };

/** Columns and row pitch (height plus gap) read from the mounted items; null without layout (jsdom) or with no items. */
function geometry(items: HTMLElement[]): Geometry | null {
  const first = items[0];
  if (!first) return null;
  const top0 = first.getBoundingClientRect().top;
  let cols = 1;
  while (cols < items.length && Math.abs(items[cols]!.getBoundingClientRect().top - top0) < 1) cols++;
  const below = items[cols];
  const rowH = below ? below.getBoundingClientRect().top - top0 : 0;
  return rowH > 0 ? { cols, rowH } : null;
}

const padded = (px: number, own: string | undefined) => (own ? `calc(${own} + ${px}px)` : px);

const keyboardFocus = (el: Element) => {
  if (document.documentElement.getAttribute("data-input") === "pad") return true;
  try {
    return el.matches(":focus-visible");
  } catch {
    return true;
  }
};

export type Windowed<T> = {
  shown: ReadonlyArray<T>;
  /** The index in `items` of `shown[0]`. */
  offset: number;
  /** Block padding that stands in for the rows above and below the window, so the page keeps its full height. */
  style: CSSProperties | undefined;
  /** Scrolls so the item at `index` is mounted and in view, then hands its element (the one carrying `idAttr`) to `then`. */
  reveal: (index: number, then?: (el: HTMLElement) => void) => void;
};

/**
 * Windowing for a long grid or list that scrolls with the page (Pass seven): only the rows near the viewport are mounted,
 * the rest are padding. `itemSelector` picks the items among the container's children (other children, like the A to Z
 * strip, are left alone); `idOf` and `idAttr` tie a DOM item to its index, so a focused item is never unmounted under a
 * keyboard or D-pad user. Up to `WINDOW_FROM` items, and until the layout can be read (the first frame, or jsdom), it
 * mounts progressively as before.
 * `ownPad` is the container's own block padding as CSS (the inline padding replaces it). Plain padding, not an inherited
 * custom property: changing one of those restyles every tile under the container on each step of the window.
 */
export function useWindowed<T>(items: ReadonlyArray<T>, ref: RefObject<HTMLElement | null>, itemSelector: string, idOf: (item: T) => string, idAttr: string, ownPad?: string): Windowed<T> {
  const on = items.length > WINDOW_FROM;
  const [geo, setGeo] = useState<Geometry | null>(null);
  const windowed = on && geo !== null;
  // Mounts progressively until the window can decide (a short list, or no layout read yet).
  const progressive = useProgressive(windowed ? NONE : items) as ReadonlyArray<T>;
  const [force, setForce] = useState(0);
  const [win, setWin] = useState<RowWindow | null>(null);
  const rows = geo ? Math.ceil(items.length / geo.cols) : 0;
  const end = on && geo && win ? Math.min(win.end, rows) : 0;
  const start = on && geo && win ? Math.min(win.start, end) : 0;
  // What the last render used, for the measurements that run after it (scroll, focus, resize).
  const live = useRef({ items, geo, idOf, start, on });
  useLayoutEffect(() => {
    live.current = { items, geo, idOf, start, on };
  });

  const update = useCallback(() => {
    const el = ref.current;
    if (!el || !live.current.on) return;
    const mounted = Array.from(el.querySelectorAll<HTMLElement>(`:scope > ${itemSelector}`));
    const g = geometry(mounted) ?? live.current.geo;
    if (!g) return;
    setGeo((cur) => (cur && cur.cols === g.cols && Math.abs(cur.rowH - g.rowH) < 0.5 ? cur : g));
    const { items: all, idOf: id } = live.current;
    const rows = Math.ceil(all.length / g.cols);
    const active = document.activeElement;
    let keep: number | null = null;
    if (active && el.contains(active) && keyboardFocus(active)) {
      const owner = active.closest<HTMLElement>(`[${idAttr}]`)?.getAttribute(idAttr);
      const index = owner ? all.findIndex((t) => id(t) === owner) : -1;
      if (index >= 0) keep = Math.floor(index / g.cols);
    }
    // Where row 0 would be: the first mounted item, less the rows the window leaves out above it.
    const origin = (mounted[0]?.getBoundingClientRect().top ?? el.getBoundingClientRect().top) - live.current.start * g.rowH;
    const next = rowWindow(rows, g.rowH, origin, window.innerHeight, keep);
    setWin((cur) => (cur && cur.start === next.start && cur.end === next.end ? cur : next));
  }, [ref, itemSelector, idAttr]);

  if (!on && win) setWin(null);
  useLayoutEffect(() => {
    if (!win) update();
  });
  useEffect(() => update(), [items, update]);

  useEffect(() => {
    let frame = 0;
    const soon = () => {
      if (!frame) frame = requestAnimationFrame(() => ((frame = 0), update()));
    };
    window.addEventListener("scroll", soon, { passive: true });
    window.addEventListener("resize", soon);
    // Focus moves at key-repeat speed: the window follows it at once, so the next Tab or arrow already finds the next row.
    document.addEventListener("focusin", update);
    const ro = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(soon);
    if (ref.current) ro?.observe(ref.current);
    return () => {
      cancelAnimationFrame(frame);
      window.removeEventListener("scroll", soon);
      window.removeEventListener("resize", soon);
      document.removeEventListener("focusin", update);
      ro?.disconnect();
    };
  }, [ref, update]);

  const reveal = useCallback(
    (index: number, then?: (el: HTMLElement) => void) => {
      const el = ref.current;
      const g = live.current.geo;
      const find = () => {
        const item = live.current.items[index];
        return item === undefined ? null : (el?.querySelector<HTMLElement>(`[${idAttr}="${CSS.escape(live.current.idOf(item))}"]`) ?? null);
      };
      const first = el?.querySelector<HTMLElement>(`:scope > ${itemSelector}`);
      if (!live.current.on) setForce(index + 1);
      else if (first && g) window.scrollTo({ top: window.scrollY + first.getBoundingClientRect().top + (Math.floor(index / g.cols) - live.current.start) * g.rowH });
      const settle = (tries: number) => {
        const target = find();
        if (target) {
          target.scrollIntoView?.({ block: "start" });
          then?.(target);
        } else if (tries > 0) requestAnimationFrame(() => (update(), settle(tries - 1)));
      };
      requestAnimationFrame(() => (update(), settle(10)));
    },
    [ref, itemSelector, idAttr, update],
  );

  if (!on || !geo || !win) return { shown: force > progressive.length ? items.slice(0, force) : progressive, offset: 0, style: undefined, reveal };
  return {
    shown: items.slice(start * geo.cols, end * geo.cols),
    offset: start * geo.cols,
    style: { paddingTop: padded(start * geo.rowH, ownPad), paddingBottom: padded(Math.max(0, rows - end) * geo.rowH, ownPad) },
    reveal,
  };
}
