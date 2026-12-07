import type { SyncState } from "../../shell/sync";

/**
 * Starts a Steam refresh and runs `after` when it ends. A sync already running read its key before this one was saved,
 * so joining it would never count the new key: wait for it to end, then start Steam's own.
 */
export function startSteamAfter(sync: Pick<SyncState, "scope" | "start">, after: () => void): void {
  if (sync.scope === null) sync.start("steam", after);
  else sync.start(sync.scope, () => sync.start("steam", after));
}
