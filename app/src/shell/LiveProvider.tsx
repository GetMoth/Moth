import { useEffect, useMemo, useState, type ReactNode } from "react";
import { useApi } from "../api";
import { LiveContext, LiveFlagsContext, stillSame, type LiveLoad } from "./liveState";
import { messageOf } from "../api/errors";

export const LIVE_POLL_MS = 4000;
export const LIVE_RETRY_MS = 15000;

export function LiveProvider({ children, pollMs = LIVE_POLL_MS, retryMs = LIVE_RETRY_MS }: { children: ReactNode; pollMs?: number; retryMs?: number }) {
  const api = useApi();
  const [load, setLoad] = useState<LiveLoad>({ kind: "loading" });

  useEffect(() => {
    let cancelled = false;
    let inFlight = false;
    let again = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const arm = (ms: number) => {
      if (cancelled) return;
      if (again) {
        again = false;
        poll();
        return;
      }
      timer = setTimeout(poll, ms);
    };
    const poll = () => {
      clearTimeout(timer);
      if (cancelled || inFlight) return;
      if (document.hidden) {
        arm(pollMs);
        return;
      }
      inFlight = true;
      api
        .getLiveStatus()
        .then((status) => {
          inFlight = false;
          if (cancelled) return;
          const at = Date.now();
          setLoad((prev) => (prev.kind === "ready" && stillSame(prev.status, status, (at - prev.fetchedAt) / 1000) ? prev : { kind: "ready", status, fetchedAt: at }));
          arm(pollMs);
        })
        .catch((e: unknown) => {
          inFlight = false;
          if (cancelled) return;
          setLoad({ kind: "error", message: messageOf(e) });
          arm(retryMs);
        });
    };
    poll();
    const refresh = () => {
      if (document.hidden) return;
      if (inFlight) again = true;
      else poll();
    };
    document.addEventListener("visibilitychange", refresh);
    const offLive = api.onLiveChanged(refresh);
    return () => {
      cancelled = true;
      offLive();
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [api, pollMs, retryMs]);

  const hasLive = load.kind === "ready" && !!load.status.live;
  const paused = load.kind === "ready" && !!load.status.live?.paused;
  const flags = useMemo(() => ({ hasLive, paused }), [hasLive, paused]);
  return (
    <LiveContext.Provider value={load}>
      <LiveFlagsContext.Provider value={flags}>{children}</LiveFlagsContext.Provider>
    </LiveContext.Provider>
  );
}
