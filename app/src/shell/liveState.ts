import { createContext, useContext } from "react";
import type { LiveStatus } from "../bindings/LiveStatus";

export type LiveLoad = { kind: "loading" } | { kind: "ready"; status: LiveStatus; fetchedAt: number } | { kind: "error"; message: string };

export const LiveContext = createContext<LiveLoad>({ kind: "loading" });

export function useLiveLoad(): LiveLoad {
  return useContext(LiveContext);
}

export function clockText(totalSecs: number): string {
  const s = Math.max(0, Math.floor(totalSecs));
  const hh = String(Math.floor(s / 3600)).padStart(2, "0");
  const mm = String(Math.floor((s % 3600) / 60)).padStart(2, "0");
  const ss = String(s % 60).padStart(2, "0");
  return `${hh}:${mm}:${ss}`;
}

