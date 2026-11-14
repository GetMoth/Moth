import { useEffect, useState, type ReactNode } from "react";
import { useApi } from "../api";
import type { LiveStatus } from "../bindings/LiveStatus";
import { LiveContext, type LiveLoad } from "./liveState";
import { messageOf } from "../api/errors";

export const LIVE_POLL_MS = 4000;
export const LIVE_RETRY_MS = 15000;

function stillSame(a: LiveStatus, b: LiveStatus): boolean {
  const ticking = !!a.live && !a.live.paused;
  return !ticking && JSON.stringify(a) === JSON.stringify(b);
}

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
          setLoad((prev) => (prev.kind === "ready" && stillSame(prev.status, status) ? prev : { kind: "ready", status, fetchedAt: Date.now() }));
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
    const onVisible = () => {
      if (document.hidden) return;
      if (inFlight) again = true;
      else poll();
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      cancelled = true;
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [api, pollMs, retryMs]);

  return <LiveContext.Provider value={load}>{children}</LiveContext.Provider>;
}
