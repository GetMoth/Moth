import { useEffect, useLayoutEffect, useRef } from "react";

/**
 * While a full-screen layer is open the screen under it is `display: none`, which collapses the page and clamps
 * scrolling. The scroll position is tracked until then (reading it after the DOM changes would already be clamped),
 * the focused element is taken in the layout phase (before the layer moves focus), and both are put back on close.
 */
export function useUnderlay(covered: boolean) {
  const y = useRef(0);
  const focus = useRef<Element | null>(null);
  const was = useRef(false);

  useEffect(() => {
    if (covered) return;
    const onScroll = () => {
      y.current = window.scrollY;
    };
    onScroll();
    window.addEventListener("scroll", onScroll, { passive: true });
    return () => window.removeEventListener("scroll", onScroll);
  }, [covered]);

  useLayoutEffect(() => {
    if (covered) {
      was.current = true;
      focus.current = document.activeElement;
      return;
    }
    if (!was.current) return;
    was.current = false;
    window.scrollTo({ top: y.current });
    const el = focus.current;
    focus.current = null;
    if (el instanceof HTMLElement && el !== document.body && el.isConnected) el.focus({ preventScroll: true });
  }, [covered]);
}
