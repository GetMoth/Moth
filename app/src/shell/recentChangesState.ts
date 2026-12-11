import { useEffect, useSyncExternalStore } from "react";
import { useApi } from "../api";

/** One change the person can still take back: the toast's sentence, its undo tokens (last change first) and when it happened. */
export type RecentChange = { id: number; text: string; tokens: ReadonlyArray<string>; at: number };

export const KEEP = 5;

let changes: ReadonlyArray<RecentChange> = [];
let next = 0;
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((l) => l());
const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => void listeners.delete(l);
};

/** Every toast with Undo lands here too, so the change can still be undone from Notifications after the toast is gone. Answers its id. */
export function rememberChange(text: string, tokens: ReadonlyArray<string>, at = Date.now()): number | null {
  if (tokens.length === 0) return null;
  const id = ++next;
  changes = [{ id, text, tokens, at }, ...changes].slice(0, KEEP);
  emit();
  return id;
}

export function forgetChange(id: number): void {
  if (!changes.some((c) => c.id === id)) return;
  changes = changes.filter((c) => c.id !== id);
  emit();
}

export function useRecentChanges(): ReadonlyArray<RecentChange> {
  return useSyncExternalStore(subscribe, () => changes);
}

/** Tells Rust which undo tokens the list shows, so a full undo store never drops one of them. Mounted once, in the shell. */
export function useKeepShownTokens(): void {
  const api = useApi();
  const shown = useRecentChanges();
  useEffect(() => {
    api.keepUndoTokens(shown.flatMap((c) => c.tokens)).catch(() => undefined);
  }, [api, shown]);
}

/** Test seam: starts the list empty again. */
export function resetRecentChanges(): void {
  changes = [];
  emit();
}
