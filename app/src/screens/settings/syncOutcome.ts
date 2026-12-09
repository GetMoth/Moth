import { useSyncExternalStore } from "react";
import type { MothApi } from "../../api/MothApi";
import type { SyncFailureView } from "../../bindings/SyncFailureView";

export type FailedSync = { failures: SyncFailureView[]; problems: string[]; thrown: string | null };

const kept = new WeakMap<MothApi, FailedSync>();
const listeners = new Set<() => void>();

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => void listeners.delete(listener);
};

export function recordSync(api: MothApi, failed: FailedSync) {
  if (failed.failures.length || failed.problems.length || failed.thrown) kept.set(api, failed);
  else kept.delete(api);
  listeners.forEach((listener) => listener());
}

export const useFailedSync = (api: MothApi): FailedSync | null => useSyncExternalStore(subscribe, () => kept.get(api) ?? null);
