import { useCallback, useEffect, useReducer, useRef } from "react";
import type { RewindChapter } from "../../bindings/RewindChapter";
import { prefersReducedMotion } from "../../fx/useReducedMotion";
import { CHAPTER_MS, TICK_MS, clampIndex, initialPlayer, isRunning, reducePlayer, stopsAt } from "./player";

/** Current chapter and the autoplay clock (README 4): ticks fill the current segment and advance after CHAPTER_MS. */
export function useRewindPlayer(chapters: readonly RewindChapter[]) {
  const [state, dispatch] = useReducer(reducePlayer, initialPlayer, (s) => ({ ...s, paused: prefersReducedMotion() }));
  const count = chapters.length;
  const chapterId = chapters[state.current]?.id;
  const running = isRunning(state, chapterId);
  const live = useRef({ state, count, chapterId });
  const elapsed = useRef(0);
  const fill = useRef<HTMLElement | null>(null);

  useEffect(() => {
    live.current = { state, count, chapterId };
  });

  const paint = useCallback((fraction: number) => {
    fill.current?.style.setProperty("transform", `scaleX(${Math.min(1, fraction)})`);
  }, []);

  const bindFill = useCallback(
    (el: HTMLElement | null) => {
      fill.current = el;
      if (el) paint(elapsed.current / CHAPTER_MS);
    },
    [paint],
  );

  const go = useCallback(
    (to: number) => {
      elapsed.current = 0;
      dispatch({ type: "to", index: clampIndex(to, live.current.count) });
    },
    [],
  );

  const step = useCallback((d: 1 | -1) => go(live.current.state.current + d), [go]);

  const replay = useCallback(() => {
    elapsed.current = 0;
    dispatch({ type: "restart" });
    if (prefersReducedMotion()) dispatch({ type: "toggle" });
  }, []);

  const toggle = useCallback(() => {
    const { state: s, count: n, chapterId: id } = live.current;
    if (!stopsAt(id)) return dispatch({ type: "toggle" });
    if (s.current >= n - 1) replay();
    else go(s.current + 1);
  }, [go, replay]);

  const hold = useCallback((on: boolean) => dispatch({ type: "hold", on }), []);

  useEffect(() => {
    if (!running) return;
    const timer = setInterval(() => {
      elapsed.current += TICK_MS;
      paint(elapsed.current / CHAPTER_MS);
      if (elapsed.current < CHAPTER_MS) return;
      const { state: s, count: n } = live.current;
      if (s.current < n - 1) go(s.current + 1);
    }, TICK_MS);
    return () => clearInterval(timer);
  }, [running, state.epoch, go, paint]);

  return { state, running, go, step, replay, toggle, hold, bindFill };
}
