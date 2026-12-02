import { AWAY_EVENT } from "./away";

export type Loop = { sync: () => void; restart: () => void; dispose: () => void };

const running = new Set<object>();

/** How many effect loops are drawing right now (the effects governor measures only while something moves). */
export function activeLoops(): number {
  return running.size;
}

/**
 * One rAF loop per canvas. It runs only while the target is on screen and the
 * tab is visible, and stops for good when `frame` returns false. `whileAway` keeps it
 * running while the window is shown but not focused, for the splash.
 */
let lastInput = -Infinity;
let lastScroll = -Infinity;
if (typeof window !== "undefined") {
  for (const kind of ["wheel", "scroll", "keydown", "pointerdown", "touchmove"])
    window.addEventListener(kind, () => {
      lastInput = performance.now();
    }, { capture: true, passive: true });
  for (const kind of ["wheel", "scroll", "touchmove"])
    window.addEventListener(kind, () => {
      lastScroll = performance.now();
    }, { capture: true, passive: true });
}

/** How long after a scroll, key or tap the effects draw at 30 fps, so the input gets the frame. */
export const INPUT_QUIET_MS = 500;
/** While the page is being scrolled the effects hold their last frame, so every frame goes to the scroll; they pick up again this long after the last wheel step. */
export const SCROLL_HOLD_MS = 150;

export function createLoop(target: Element, frame: (t: number) => boolean | void, onResume?: () => void, opts: { whileAway?: boolean } = {}): Loop {
  let raf = 0;
  let slot = -1;
  let onScreen = typeof IntersectionObserver === "undefined";
  let done = false;
  const me = {};
  const active = () => onScreen && !document.hidden && (opts.whileAway || !document.documentElement.hasAttribute("data-away")) && !done;
  const tick = (t: number) => {
    raf = 0;
    if (!active()) return void running.delete(me);
    if (performance.now() - lastScroll < SCROLL_HOLD_MS) {
      raf = requestAnimationFrame(tick);
      return;
    }
    if (t - lastInput < INPUT_QUIET_MS) {
      const now = Math.floor(t / (1000 / 30));
      if (now === slot) {
        raf = requestAnimationFrame(tick);
        return;
      }
      slot = now;
    }
    if (frame(t) === false) {
      done = true;
      running.delete(me);
      return;
    }
    raf = requestAnimationFrame(tick);
  };
  const sync = () => {
    if (active()) {
      if (!raf) {
        onResume?.();
        raf = requestAnimationFrame(tick);
        running.add(me);
      }
    } else if (raf) {
      cancelAnimationFrame(raf);
      raf = 0;
      running.delete(me);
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
      running.delete(me);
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

/** For slow full-screen layers: true on the first frame of each 1/30 s. Every layer using it draws on the same frames, so the frames between cost nothing. */
export function halfRate() {
  let at = -1;
  return (t: number) => {
    const slot = Math.floor(t / (1000 / 30));
    if (slot === at) return false;
    at = slot;
    return true;
  };
}
