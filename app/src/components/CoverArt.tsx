import { useEffect, useId, useRef, useState, useSyncExternalStore, type CSSProperties } from "react";
import { art, artColour, artHash, artInitials, artLines, artStyle } from "../brand/art";
import { MARK_VIEWBOX, MKP } from "../brand/mark";
import { t } from "../i18n/t";
import { pageTheme } from "../themes";
import { useDisplay } from "../shell/display";
import { coverFailed, coverImage, coverUrl, subscribeCoverUrls, useCoverUrlsVersion, type CoverWidth } from "./coverImage";

export type CoverArtProps = { name: string; appid?: string; filter?: string; className?: string; /** A smaller copy for a tile (480) or a row (240); none for the full picture. */ width?: CoverWidth };

/** Background-image cover box that re-renders whenever the cover URL map changes. */
export function CoverImageSpan({ name, appid, className }: { name: string; appid: string; className: string }) {
  useCoverUrlsVersion();
  return <span className={className} aria-hidden="true" style={{ backgroundImage: coverImage(name, appid) }} />;
}

/**
 * A game's picture as a layer inside a box that already has its shape. With a cover address it is a lazy, asynchronously decoded
 * <img> that fades in over a flat dark base; the generated placeholder (CSS gradients plus the name as text) is only drawn for games
 * that have no cover or whose file failed to load. In TV mode a missing cover is a flat tile with the game's name (and the name shows
 * at once while the picture loads), so offline the page reads the same as online without art.
 */
export function CoverArt({ name, appid, filter, className, width }: CoverArtProps) {
  const url = useSyncExternalStore(subscribeCoverUrls, () => coverUrl(appid, width));
  const [failed, setFailed] = useState<string | null>(null);
  const [loaded, setLoaded] = useState<string | null>(null);
  const img = useRef<HTMLImageElement>(null);

  useEffect(() => {
    const el = img.current;
    if (el && url && el.complete && el.naturalWidth > 0) setLoaded(url);
  }, [url]);

  const { tv } = useDisplay();
  const showImage = url !== null && failed !== url;
  const drawn = !showImage && !tv;
  const style: CSSProperties = { filter, ...(drawn ? { backgroundImage: art(name, pageTheme().art) } : undefined) };
  const base = showImage ? "flat" : tv ? "tile" : undefined;
  const fail = () => {
    if (url) coverFailed(url);
    setFailed(url);
  };
  return (
    <span className={className ?? "m-cover-art"} aria-hidden="true" style={style} data-base={base}>
      {tv && !(showImage && loaded === url) && <span className="m-cover-name">{name}</span>}
      {drawn && <ArtLettering name={name} />}
      {showImage && (
        <img ref={img} className="m-cover-img" src={url} alt="" loading="lazy" decoding="async" draggable={false} data-loaded={loaded === url} onLoad={() => setLoaded(url)} onError={fail} />
      )}
    </span>
  );
}

/** `n` units of the 600-wide drawing in container units. */
const cqi = (n: number) => `${((n / 600) * 100).toFixed(2)}cqi`;

/** The placeholder's lettering and mark, placed as `artSvg` places them on the 600x900 drawing (`.m-cover-ph`). */
function ArtLettering({ name }: { name: string }) {
  const gradient = `mph${useId().replace(/[^a-zA-Z0-9_-]/g, "")}`;
  const drawn = artStyle(name);
  const style = drawn === 0 || drawn === 1 || drawn === 2 ? drawn : 3;
  const pal = pageTheme().art;
  const [w0, w1, w2] = pal.wing.map(artColour);
  const lines = artLines(name).map((line, i) => <span key={i}>{line}</span>);
  const h = artHash(name);
  const cx = 150 + (h % 300);
  const cy = 180 + (h % 160);
  return (
    <span className="m-cover-ph" data-art={style} style={{ "--ph-ink": artColour(pal.ink) } as CSSProperties}>
      {style === 0 && (
        <svg className="m-cover-ph-mark" viewBox={MARK_VIEWBOX} style={{ left: cqi(cx - 96), top: cqi(cy - 93) }}>
          <defs>
            <linearGradient id={gradient} x1="0" y1="0" x2="0" y2="1">
              <stop offset="0" stopColor={w0} />
              <stop offset=".45" stopColor={w1} />
              <stop offset="1" stopColor={w2} />
            </linearGradient>
          </defs>
          <path d={MKP.wings} fill={`url(#${gradient})`} />
          <path d={MKP.head} fill={w0} />
          <path d={MKP.btns} fill={artColour(pal.ground)} />
        </svg>
      )}
      {style === 2 && (
        <span className="m-cover-ph-ini" style={{ top: cqi(cy + 300 - 134) }}>
          {artInitials(name)}
        </span>
      )}
      <span className="m-cover-ph-title">{lines}</span>
      {style === 1 && <span className="m-cover-ph-note">{t("No cover yet")}</span>}
    </span>
  );
}
