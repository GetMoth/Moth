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
    return;
  }
}

interface ProgressEntry {
  followers: Set<() => void>;
  unsubscribe: () => void;
  started: boolean;
}

const progressEntries = new WeakMap<MothApi, ProgressEntry>();

function ensureProgressEntry(api: MothApi): ProgressEntry {
  const existing = progressEntries.get(api);
  if (existing) return existing;
  const followers = new Set<() => void>();
  const unsubscribe = api.onCoversProgress(() => {
    void refreshCovers(api, false).then(() => {
      followers.forEach((cb) => cb());
    });
  });
  const entry: ProgressEntry = { followers, unsubscribe, started: false };
  progressEntries.set(api, entry);
  return entry;
}

/** While a fill runs: re-reads the cover map quietly on each `covers-progress`, then calls `cb`. Only first run's Lighting follows it. */
export function followCoverProgress(api: MothApi, cb: () => void): () => void {
  const entry = ensureProgressEntry(api);
  entry.followers.add(cb);
  return () => {
    entry.followers.delete(cb);
    if (!entry.started && entry.followers.size === 0 && progressEntries.get(api) === entry) {
      progressEntries.delete(api);
      entry.unsubscribe();
    }
  };
}

/** Loads the cover map before the first screen draws, refreshes it quietly as covers arrive, and wakes screens when a fill finishes. */
export async function startCovers(api: MothApi): Promise<void> {
  await refreshCovers(api);
  const entry = ensureProgressEntry(api);
  if (entry.started) return;
  try {
    api.onCoversChanged(() => void refreshCovers(api));
    entry.started = true;
  } catch (err) {
    if (entry.followers.size === 0 && progressEntries.get(api) === entry) {
      progressEntries.delete(api);
      entry.unsubscribe();
    }
    throw err;
  }
}
