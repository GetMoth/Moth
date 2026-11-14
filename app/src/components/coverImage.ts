import { art, flatArt } from "../brand/art";
import { pageTheme } from "../themes";

/** Where covers live, as the backend reports it; replaced as a whole when covers change. */
let urls: Readonly<Record<string, string>> = {};

let showCovers = true;

const flagListeners = new Set<() => void>();

/** Calls `cb` when a cover flag changes, so the app can draw its covers again. */
export function onCoverFlagsChanged(cb: () => void): () => void {
  flagListeners.add(cb);
  return () => void flagListeners.delete(cb);
}

/** Off: every game shows its generated placeholder, a text-only Library. */
export function setShowCovers(on: boolean): void {
  showCovers = on;
}

let flat = false;

/** TV mode: a game without a cover shows a flat tile with its name instead of the generated art. */
export function setFlatCovers(on: boolean): void {
  if (flat === on) return;
  flat = on;
  flagListeners.forEach((cb) => cb());
}

export function setCoverUrls(next: Record<string, string>): void {
  urls = next;
}

export function coverImage(name: string, appid?: string): string {
  const pal = pageTheme().art;
  const placeholder = flat ? flatArt(name, pal) : art(name, pal);
  const url = appid && showCovers ? urls[appid] : undefined;
  return url ? `url("${url}"), ${placeholder}` : placeholder;
}

const ART = /^(art:\/\/|https?:\/\/art\.localhost\/)/;

/** The locally cached cover address (`art://`), or null when the game's cover is not on this device yet. */
export function cachedCoverUrl(appid?: string): string | null {
  const url = appid ? urls[appid] : undefined;
  return url && ART.test(url) ? url : null;
}

/** The address of the game's cover when the backend has one and covers are on; null means the generated placeholder is the art. */
export function coverUrl(appid?: string): string | null {
  return appid && showCovers ? (urls[appid] ?? null) : null;
}
