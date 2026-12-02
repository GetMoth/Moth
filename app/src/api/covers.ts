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

/** Newest response wins: a slow earlier read never overwrites a fresher cover map. */
export async function refreshCovers(api: MothApi): Promise<void> {
  const id = ++issued;
  try {
    const urls = await api.getCoverUrls();
    if (id < applied) return;
    applied = id;
    setCoverUrls(urls);
    refreshed.forEach((cb) => cb());
  } catch {
    // Covers fall back to the generated placeholder; nothing else depends on them.
  }
}

/** Loads the cover map before the first screen draws, and again whenever the backend caches more. */
export async function startCovers(api: MothApi): Promise<void> {
  await refreshCovers(api);
  api.onCoversChanged(() => void refreshCovers(api));
}
