import { createContext, useContext } from "react";
import type { SyncScope } from "../bindings/SyncScope";
import type { SyncProgress } from "../bindings/SyncProgress";
import type { SyncSummary } from "../bindings/SyncSummary";
import type { SyncStatus } from "../bindings/SyncStatus";

export type SyncState = {
  /** A store id, "all", or null when idle. */
  scope: SyncScope | null;
  progress: SyncProgress | null;
  /** Rust's words for the Sync all button, its refusal and the palette entries; null until the view loads. */
  copy: SyncStatus | null;
  /** Starts a sync, or joins the one running; `onEnd` runs when that sync ends, however it ends. */
  start: (scope: SyncScope, onEnd?: () => void) => void;
  cancel: () => void;
};

export const SyncContext = createContext<SyncState | null>(null);

export function useSync(): SyncState {
  const s = useContext(SyncContext);
  if (!s) throw new Error("useSync() must be used inside <SyncProvider>.");
  return s;
}

/** Rust's words for how a sync ended: the toast, then anything worth knowing, then what failed. */
export function summaryText(s: SyncSummary): string {
  return [s.toast, ...s.notes, ...s.failures].join(" · ");
}
