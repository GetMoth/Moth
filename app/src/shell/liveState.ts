import { createContext, useContext } from "react";
import type { LiveStatus } from "../bindings/LiveStatus";

export type LiveLoad = { kind: "loading" } | { kind: "ready"; status: LiveStatus; fetchedAt: number } | { kind: "error"; message: string };

export const LiveContext = createContext<LiveLoad>({ kind: "loading" });

export function useLiveLoad(): LiveLoad {
  return useContext(LiveContext);
}

export type LiveFlags = { hasLive: boolean; paused: boolean };

export const LiveFlagsContext = createContext<LiveFlags>({ hasLive: false, paused: false });

export function useLiveFlags(): LiveFlags {
  return useContext(LiveFlagsContext);
}

export const LIVE_DRIFT_SECS = 2;

export function stillSame(a: LiveStatus, b: LiveStatus, elapsedSecs: number): boolean {
  if (!a.live || !b.live || a.live.paused) return JSON.stringify(a) === JSON.stringify(b);
  const expected = a.live.played_secs + Math.max(0, elapsedSecs);
  if (Math.abs(b.live.played_secs - expected) > LIVE_DRIFT_SECS) return false;
  return JSON.stringify({ ...a, live: { ...a.live, played_secs: 0 } }) === JSON.stringify({ ...b, live: { ...b.live, played_secs: 0 } });
}


export function clockText(totalSecs: number): string {
  const s = Math.max(0, Math.floor(totalSecs));
  const hh = String(Math.floor(s / 3600)).padStart(2, "0");
  const mm = String(Math.floor((s % 3600) / 60)).padStart(2, "0");
  const ss = String(s % 60).padStart(2, "0");
  return `${hh}:${mm}:${ss}`;
}

