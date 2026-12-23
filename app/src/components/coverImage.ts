import { useSyncExternalStore } from "react";
import { art, flatArt } from "../brand/art";
import { pageTheme } from "../themes";

/** Where covers live, as the backend reports it; replaced as a whole when covers change. */
let urls: Readonly<Record<string, string>> = {};
let urlsVersion = 0;

let showCovers = true;

const flagListeners = new Set<() => void>();
const urlListeners = new Set<() => void>();

function notifyUrls(): void {
  urlsVersion += 1;
  urlListeners.forEach((cb) => cb());
}

/** Calls `cb` when the cover URL map or visibility changes, so tiles can paint progressively without reloading views. */
export function subscribeCoverUrls(cb: () => void): () => void {
  urlListeners.add(cb);
  return () => void urlListeners.delete(cb);
}

export function getCoverUrlsVersion(): number {
  return urlsVersion;
}

/** Re-renders the caller when the cached cover URL map updates (without waking screen IPC reloads). */
export function useCoverUrlsVersion(): number {
  return useSyncExternalStore(subscribeCoverUrls, getCoverUrlsVersion);
}

/** Calls `cb` when a cover flag changes, so the app can draw its covers again. */
export function onCoverFlagsChanged(cb: () => void): () => void {
  flagListeners.add(cb);
  return () => void flagListeners.delete(cb);
}

/** Off: every game shows its generated placeholder, a text-only Library. */
export function setShowCovers(on: boolean): void {
  if (showCovers === on) return;
  showCovers = on;
  notifyUrls();
}

let flat = false;

/** TV mode: a game without a cover shows a flat tile with its name instead of the generated art. */
export function setFlatCovers(on: boolean): void {
  if (flat === on) return;
  flat = on;
  flagListeners.forEach((cb) => cb());
}

function sameUrls(a: Readonly<Record<string, string>>, b: Readonly<Record<string, string>>): boolean {
  const keys = Object.keys(b);
  if (keys.length !== Object.keys(a).length) return false;
  for (const k of keys) {
    if (a[k] !== b[k]) return false;
  }
  return true;
}

export function setCoverUrls(next: Record<string, string>): void {
  if (sameUrls(urls, next)) return;
  urls = next;
  notifyUrls();
}

/**
 * The widths the `art://` handler keeps smaller copies at (`src-tauri/src/art_thumbs.rs`). Ask for the one that covers the box at DPR 2:
 * 480 for a Library tile (about 185 CSS px), 240 for a row or a small thumb. Leave it out for the card hero and anything large.
 */
export type CoverWidth = 240 | 480;

/** `url` with the `w` parameter when it is a local cover the handler can shrink; wide art and remote covers stay as they are. */
export function sized(url: string, width?: CoverWidth): string {
  if (!width || !ART.test(url) || url.includes("fit=wide")) return url;
  return `${url}${url.includes("?") ? "&" : "?"}w=${width}`;
}

function placeholder(name: string): string {
  const pal = pageTheme().art;
  return flat ? flatArt(pal) : art(name, pal);
}

/** A cover address the page has asked for: the custom property its placeholder layer reads, and whether the file failed. */
type Watched = { slot: string; name: string; failed: boolean };
const watched = new Map<string, Watched>();
let toFill: Watched[] = [];

/**
 * Starts one probe per cover address (an `Image` for the same address, so the browser shares the request with the background) and gives
 * back the custom property the background's placeholder layer reads. The property stays unset, so a loading cover shows its element's
 * plain base colour, until the probe (or a `CoverArt` <img>) reports that the file failed.
 */
function watch(src: string, name: string): Watched {
  let w = watched.get(src);
  if (w) return w;
  w = { slot: `--moth-cover-${watched.size.toString(36)}`, name, failed: false };
  watched.set(src, w);
  if (typeof Image !== "undefined") {
    const probe = new Image();
    probe.onerror = () => coverFailed(src);
    probe.src = src;
  }
  return w;
}

function fill(): void {
  const root = typeof document !== "undefined" ? document.documentElement : null;
  for (const w of toFill) root?.style.setProperty(w.slot, placeholder(w.name));
  toFill = [];
}

/**
 * A cover file failed to load: from now on `coverImage` answers with the placeholder for that address, and backgrounds already drawn
 * with it get the placeholder through their custom property (one style pass per frame, however many fail together).
 */
export function coverFailed(src: string): void {
  const w = watched.get(src);
  if (!w) {
    watched.set(src, { slot: "", name: "", failed: true });
    return;
  }
  if (w.failed) return;
  w.failed = true;
  if (!w.slot) return;
  toFill.push(w);
  if (toFill.length > 1) return;
  if (typeof requestAnimationFrame === "function") requestAnimationFrame(fill);
  else fill();
}

/**
 * A game's picture as CSS background layers. With a cover address: the cover over a placeholder layer that is empty until the file
 * fails (so a loading cover shows the element's base colour). Without one, or once it failed: the generated placeholder, which is
 * gradients only (`art`), or a flat tile in TV mode.
 */
export function coverImage(name: string, appid?: string, width?: CoverWidth): string {
  const url = appid && showCovers ? urls[appid] : undefined;
  if (!url) return placeholder(name);
  const src = sized(url, width);
  const w = watch(src, name);
  return w.failed ? placeholder(name) : `url("${src}"), var(${w.slot}, none)`;
}

const ART = /^(art:\/\/|https?:\/\/art\.localhost\/)/;

/** The locally cached cover address (`art://`), or null when the game's cover is not on this device yet. */
export function cachedCoverUrl(appid?: string): string | null {
  const url = appid ? urls[appid] : undefined;
  return url && ART.test(url) ? url : null;
}

/** The address of the game's cover when the backend has one and covers are on; null means the generated placeholder is the art. */
export function coverUrl(appid?: string, width?: CoverWidth): string | null {
  const url = appid && showCovers ? urls[appid] : undefined;
  return url ? sized(url, width) : null;
}
