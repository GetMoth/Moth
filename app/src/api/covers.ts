import { setCoverUrls } from "../components/coverImage";
import type { MothApi } from "./MothApi";

const refreshed = new Set<() => void>();

/** Calls `cb` after each refresh of the cover map, so screens showing covers can draw again. */
export function onCoverUrlsRefreshed(cb: () => void): () => void {
  refreshed.add(cb);
  return () => void refreshed.delete(cb);
}

let issued = 0;
let applied = 0;
let told = 0;

const wake = (id: number) => {
  told = id;
  refreshed.forEach((cb) => cb());
};

/** Newest response wins: a slow earlier read never overwrites a fresher cover map. `tell: false` updates the map without waking the screens;
 * a telling read overtaken by a quiet one still wakes them, once, for the map that won. */
export async function refreshCovers(api: MothApi, tell = true): Promise<void> {
  const id = ++issued;
  try {
    const urls = await api.getCoverUrls();
    if (id < applied) {
      if (tell && told < applied) wake(applied);
      return;
    }
    applied = id;
    setCoverUrls(urls);
    if (tell) wake(id);
  } catch {
    // Covers fall back to the generated placeholder; nothing else depends on them.
  }
}

/** While a fill runs: re-reads the cover map quietly on each `covers-progress`, then calls `cb`. Only first run's Lighting follows it. */
export function followCoverProgress(api: MothApi, cb: () => void): () => void {
  return api.onCoversProgress(() => void refreshCovers(api, false).then(cb));
}

/** Loads the cover map before the first screen draws, and again whenever the backend caches more. */
export async function startCovers(api: MothApi): Promise<void> {
  await refreshCovers(api);
  api.onCoversChanged(() => void refreshCovers(api));
}
