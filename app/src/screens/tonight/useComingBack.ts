import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { ComingBackView } from "../../bindings/ComingBackView";
import { useDisplay } from "../../shell/display";
import { useLiveLoad } from "../../shell/liveState";

/**
 * TV and controller mode only: the recording of a game has ended while Moth was out of focus, and now Moth has the focus
 * back. The backend decides whether the session was long enough to ask about (`getComingBack` answers null otherwise).
 */
export function useComingBack() {
  const api = useApi();
  const { tv } = useDisplay();
  const load = useLiveLoad();
  const live = load.kind === "ready" ? (load.status.live?.appid ?? null) : undefined;
  const [view, setView] = useState<ComingBackView | null>(null);
  const following = useRef<string | null>(null);
  const away = useRef(false);
  const pending = useRef<string | null>(null);
  const recording = useRef(false);
  useEffect(() => {
    recording.current = !!live;
  }, [live]);

  const ask = useCallback(() => {
    const appid = pending.current;
    if (!appid || !document.hasFocus() || document.hidden) return;
    pending.current = null;
    void api.getComingBack(appid).then(
      (v) => {
        setView(v && !recording.current ? v : null);
      },
      () => undefined,
    );
  }, [api]);

  useEffect(() => {
    if (!tv || live === undefined) return;
    if (live) {
      following.current = live;
      pending.current = null;
      if (!document.hasFocus()) away.current = true;
      return;
    }
    if (following.current && away.current) {
      pending.current = following.current;
      ask();
    }
    following.current = null;
    away.current = false;
  }, [tv, live, ask]);

  useEffect(() => {
    if (!tv) return;
    const onBlur = () => {
      if (following.current) away.current = true;
    };
    window.addEventListener("blur", onBlur);
    window.addEventListener("focus", ask);
    return () => {
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("focus", ask);
    };
  }, [tv, ask]);

  return { view: tv && !live ? view : null, dismiss: useCallback(() => setView(null), []) };
}
