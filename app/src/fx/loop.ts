import { AWAY_EVENT } from "./away";

export type Loop = { sync: () => void; restart: () => void; dispose: () => void };

/**
 * One rAF loop per canvas. It runs only while the target is on screen and the
 * tab is visible, and stops for good when `frame` returns false. `whileAway` keeps it
 * running while the window is shown but not focused, for the splash.
 */
export function createLoop(target: Element, frame: (t: number) => boolean | void, onResume?: () => void, opts: { whileAway?: boolean } = {}): Loop {
  let raf = 0;
  let onScreen = typeof IntersectionObserver === "undefined";
  let done = false;
  const active = () => onScreen && !document.hidden && (opts.whileAway || !document.documentElement.hasAttribute("data-away")) && !done;
  const tick = (t: number) => {
    raf = 0;
    if (!active()) return;
    if (frame(t) === false) {
      done = true;
      return;
    }
    raf = requestAnimationFrame(tick);
  };
  const sync = () => {
    if (active()) {
      if (!raf) {
        onResume?.();
        raf = requestAnimationFrame(tick);
      }
    } else if (raf) {
      cancelAnimationFrame(raf);
      raf = 0;
    }
  };
  const io = typeof IntersectionObserver === "undefined" ? null : new IntersectionObserver((entries) => {
    onScreen = entries[entries.length - 1]?.isIntersecting ?? onScreen;
    sync();
  });
  io?.observe(target);
  document.addEventListener("visibilitychange", sync);
  document.addEventListener(AWAY_EVENT, sync);
  sync();
  return {
    sync,
    restart: () => {
      done = false;
      sync();
    },
    dispose: () => {
      cancelAnimationFrame(raf);
      raf = 0;
      done = true;
      io?.disconnect();
      document.removeEventListener("visibilitychange", sync);
      document.removeEventListener(AWAY_EVENT, sync);
    },
  };
}

export function observeSize(target: Element, onSize: () => void): () => void {
  if (typeof ResizeObserver === "undefined") return () => undefined;
  const ro = new ResizeObserver(onSize);
  ro.observe(target);
  return () => ro.disconnect();
}

export function context2d(cv: HTMLCanvasElement): CanvasRenderingContext2D | null {
  try {
    return cv.getContext("2d");
  } catch {
    return null;
  }
}

export const TAU = 6.283;
