import { useSyncExternalStore } from "react";
import type { MothApi } from "../../api/MothApi";
import type { SyncFailureView } from "../../bindings/SyncFailureView";

export type FailedSync = { failures: SyncFailureView[]; problems: string[]; thrown: string | null };

export const FAILED_SYNC_MS = 60_000;

const kept = new WeakMap<MothApi, FailedSync>();
const expiries = new WeakMap<MothApi, ReturnType<typeof setTimeout>>();
const listeners = new Set<() => void>();

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => void listeners.delete(listener);
};

export function recordSync(api: MothApi, failed: FailedSync) {
  clearTimeout(expiries.get(api));
  if (failed.failures.length || failed.problems.length || failed.thrown) {
    kept.set(api, failed);
    expiries.set(api, setTimeout(() => clearSync(api), FAILED_SYNC_MS));
  } else kept.delete(api);
  listeners.forEach((listener) => listener());
}

export const clearSync = (api: MothApi) => recordSync(api, { failures: [], problems: [], thrown: null });

export const useFailedSync = (api: MothApi): FailedSync | null => useSyncExternalStore(subscribe, () => kept.get(api) ?? null);
