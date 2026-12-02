import { useEffect } from "react";

/**
 * Calls `look` at once and every `everyMs` while the page is shown. A tick that falls while `document.hidden` is skipped, and
 * the first time the page is shown again after a skipped tick, `look` runs once. `alive` turns false when `look` changes or
 * the component unmounts, so a late answer can be dropped.
 */
export function useShownPoll(look: (alive: () => boolean) => void, everyMs: number): void {
  useEffect(() => {
    let live = true;
    let missed = false;
    const alive = () => live;
    look(alive);
    const timer = setInterval(() => {
      if (document.hidden) missed = true;
      else look(alive);
    }, everyMs);
    const onShow = () => {
      if (document.hidden || !missed) return;
      missed = false;
      look(alive);
    };
    document.addEventListener("visibilitychange", onShow);
    return () => {
      live = false;
      clearInterval(timer);
      document.removeEventListener("visibilitychange", onShow);
    };
  }, [look, everyMs]);
}
