import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { COMPACT_MAX_H, type LightingFit } from "./fieldLayout";

/** The narrowest page width (page pixels) at which the full and the compact foot were seen to hold their content. */
export type FootNeed = { full: number; compact: number };
export const NO_NEED: FootNeed = { full: 0, compact: 0 };

/** The foot layout to draw: `base` (`lightingFit`, from the page size) stepped down while the page is narrower than the width `need` says
 * that layout's content takes; a short page keeps the compact row. */
export function footFit(base: LightingFit, w: number, h: number, need: FootNeed): LightingFit {
  const fit = base === undefined && w < need.full ? "compact" : base;
  return fit === "compact" && h > COMPACT_MAX_H && w < need.compact ? "narrow" : fit;
}

/** Layout offsets are whole pixels, so a part may read one pixel past a foot it fits. */
const ROUNDING = 1;

/** `need` after the `fit` layout, drawn at page width `w`, spilled `overflow` page pixels past its foot. It only grows, so a layout dropped
 * for being too wide comes back only once the page is wider than its content, and the choice never flips back and forth. */
export function grownNeed(need: FootNeed, fit: LightingFit, w: number, overflow: number): FootNeed {
  if (overflow <= ROUNDING || fit === "narrow") return need;
  const key = fit === undefined ? "full" : "compact";
  const at = Math.ceil(w + overflow) + 1;
  return at > need[key] ? { ...need, [key]: at } : need;
}

/** Whether the page's fonts are still loading: a width read now is the fallback font's and must be read again once they are in. */
const fontsLoading = () => typeof document !== "undefined" && !!document.fonts && document.fonts.status !== "loaded";

/** `footFit` for the foot `foot` on a `w` x `h` page, measuring how far the drawn layout's parts (the counters and the side) spill past the
 * foot whenever the foot, its counters or its side change size. Layout offsets, not `scrollWidth`, so a focused button's scale on a TV is
 * no spill. `drawn` says the foot is on the page. What it learnt is kept for the page's language, and forgotten once when fonts that were
 * still loading come in, so a width learnt from a fallback font is measured again with the real one. */
export function useFootFit(foot: RefObject<HTMLElement | null>, base: LightingFit, w: number, h: number, lang: string, drawn = true): LightingFit {
  const [seen, setSeen] = useState<{ lang: string; need: FootNeed }>({ lang, need: NO_NEED });
  const [fontsIn, setFontsIn] = useState(0);
  const early = useRef(false);
  const need = seen.lang === lang ? seen.need : NO_NEED;
  const fit = footFit(base, w, h, need);
  useEffect(() => {
    const fonts = typeof document === "undefined" ? undefined : document.fonts;
    if (!fonts?.addEventListener) return;
    let live = true;
    const loaded = () => {
      if (!live || !early.current || fontsLoading()) return;
      early.current = false;
      setSeen((prev) => ({ lang: prev.lang, need: NO_NEED }));
      setFontsIn((n) => n + 1);
    };
    fonts.addEventListener("loadingdone", loaded);
    void fonts.ready.then(loaded, () => undefined);
    return () => {
      live = false;
      fonts.removeEventListener("loadingdone", loaded);
    };
  }, []);
  useLayoutEffect(() => {
    const el = foot.current;
    if (!el) return;
    const read = () => {
      const overflow = Math.max(0, ...[...el.children].map((c) => (c instanceof HTMLElement ? Math.max(c.offsetLeft + c.offsetWidth - el.clientWidth, -c.offsetLeft) : 0)));
      if (overflow > ROUNDING && fontsLoading()) early.current = true;
      setSeen((prev) => {
        const was = prev.lang === lang ? prev.need : NO_NEED;
        const next = grownNeed(was, fit, w, overflow);
        return next === was && prev.lang === lang ? prev : { lang, need: next };
      });
    };
    read();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(read);
    for (const t of [el, ...el.querySelectorAll<HTMLElement>(".fr-counters, .fr-counter-n, .fr-lside")]) ro.observe(t);
    return () => ro.disconnect();
  }, [foot, fit, w, h, lang, drawn, fontsIn]);
  return fit;
}
