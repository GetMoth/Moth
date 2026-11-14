import { useEffect, useRef } from "react";
import type { PadSource } from "./padSource";
import type { PadEvent, PadSnapshot, PadState } from "./padState";

export type PadLoopOptions = {
  source: PadSource;
  state: PadState;
  enabled: boolean;
  onEvents: (events: PadEvent[], pads: ReadonlyArray<PadSnapshot>) => void;
  onConnected: (connected: boolean, pads: ReadonlyArray<PadSnapshot>) => void;
  doc?: Document;
};

/** The window is in front and the page is showing: the only time Moth may look at the pad. A game in front keeps its input. */
export function mayRead(doc: Document): boolean {
  return doc.hasFocus() && doc.visibilityState === "visible";
}

/**
 * One requestAnimationFrame loop that runs from the first connected pad to the last disconnect. While Moth is not the
 * focused window the loop keeps ticking but never reads, and on coming back it forgets what was held so nothing pressed in
 * the game leaks into Moth.
 */
export function usePadLoop({ source, state, enabled, onEvents, onConnected, doc }: PadLoopOptions) {
  const latest = useRef({ onEvents, onConnected });
  useEffect(() => {
    latest.current = { onEvents, onConnected };
  });

  useEffect(() => {
    if (!enabled) return;
    const d = doc ?? document;
    let raf = 0;
    let reading = false;
    let running = false;
    let alive = true;

    const tick = (now: number) => {
      if (!alive) return;
      const may = mayRead(d);
      if (may && !reading) state.resync();
      reading = may;
      if (may) {
        const pads = source.read();
        const events = state.update(pads, now);
        if (events.length > 0) latest.current.onEvents(events, pads);
      }
      raf = requestAnimationFrame(tick);
    };

    const start = () => {
      if (running) return;
      running = true;
      reading = false;
      raf = requestAnimationFrame(tick);
    };
    const stop = () => {
      if (!running) return;
      running = false;
      cancelAnimationFrame(raf);
      state.resync();
    };

    const onCount = (count: number) => {
      const pads = count > 0 && mayRead(d) ? source.read() : [];
      latest.current.onConnected(count > 0, pads);
      if (count > 0) start();
      else stop();
    };

    const off = source.watch(onCount);
    if (mayRead(d)) {
      const pads = source.read();
      if (pads.length > 0) onCount(pads.length);
    }
    return () => {
      alive = false;
      off();
      cancelAnimationFrame(raf);
      state.resync();
    };
  }, [source, state, enabled, doc]);
}
