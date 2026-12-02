import { useEffect, useState } from "react";

/**
 * The time, ticking every `everyMs` while `active`. It stands still while the window is hidden (in the tray during a game, the
 * moment a session clock runs) and catches up the moment it is shown again.
 */
export function useNow(active: boolean, everyMs = 1000): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return;
    let t: ReturnType<typeof setInterval> | undefined;
    const start = () => (t = setInterval(() => setNow(Date.now()), everyMs));
    const sync = () => {
      if (document.hidden) {
        clearInterval(t);
        t = undefined;
      } else if (t === undefined) {
        setNow(Date.now());
        start();
      }
    };
    if (!document.hidden) start();
    document.addEventListener("visibilitychange", sync);
    return () => {
      clearInterval(t);
      document.removeEventListener("visibilitychange", sync);
    };
  }, [active, everyMs]);
  return now;
}
