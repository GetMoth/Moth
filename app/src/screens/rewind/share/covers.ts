import { artSvg } from "../../../brand/art";
import { pageTheme } from "../../../themes";
import type { CoverRef } from "../../../bindings/CoverRef";
import { cachedCoverUrl } from "../../../components/coverImage";

export const placeholderUrl = (name: string) => `data:image/svg+xml;charset=utf-8,${encodeURIComponent(artSvg(name, pageTheme().art))}`;

/** Addresses to try for a cover on the share canvas: the cached `art://` copy, then the generated placeholder. Never a CDN address. */
export function coverCandidates(cover: CoverRef): string[] {
  const cached = cachedCoverUrl(cover.appid);
  return cached ? [cached, placeholderUrl(cover.name)] : [placeholderUrl(cover.name)];
}

export type Picture = { source: CanvasImageSource; width: number; height: number };
export type PictureLoader = (url: string) => Promise<Picture | null>;

export async function loadCover(cover: CoverRef, load: PictureLoader, candidates: (cover: CoverRef) => string[] = coverCandidates): Promise<Picture | null> {
  for (const url of candidates(cover)) {
    const pic = await load(url);
    if (pic) return pic;
  }
  return null;
}

/** Loads with `crossOrigin` set, so a cover the page may not read fails to load instead of tainting the canvas. */
export const loadPicture: PictureLoader = (url) =>
  new Promise((resolve) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => resolve({ source: img, width: img.naturalWidth || 1, height: img.naturalHeight || 1 });
    img.onerror = () => resolve(null);
    img.src = url;
  });
