import { useEffect, useRef, useState, type CSSProperties } from "react";
import { art } from "../brand/art";
import { pageTheme } from "../themes";
import { useDisplay } from "../shell/display";
import { coverUrl } from "./coverImage";

export type CoverArtProps = { name: string; appid?: string; filter?: string; className?: string };

/**
 * A game's picture as a layer inside a box that already has its shape. With a cover address it is a lazy, asynchronously decoded
 * <img> that fades in over a flat dark base: the generated placeholder is an SVG that costs about 1.5 ms to draw each, so it is
 * only drawn for games that have no cover (or whose file failed to load). In TV mode a missing cover is a flat tile with the
 * game's name (and the name shows at once while the picture loads), so offline the page reads the same as online without art.
 */
export function CoverArt({ name, appid, filter, className }: CoverArtProps) {
  const url = coverUrl(appid);
  const [failed, setFailed] = useState<string | null>(null);
  const [loaded, setLoaded] = useState<string | null>(null);
  const img = useRef<HTMLImageElement>(null);

  useEffect(() => {
    const el = img.current;
    if (el && url && el.complete && el.naturalWidth > 0) setLoaded(url);
  }, [url]);

  const { tv } = useDisplay();
  const showImage = url !== null && failed !== url;
  const style: CSSProperties = { filter, ...(showImage || tv ? undefined : { backgroundImage: art(name, pageTheme().art) }) };
  const base = showImage ? "flat" : tv ? "tile" : undefined;
  return (
    <span className={className ?? "m-cover-art"} aria-hidden="true" style={style} data-base={base}>
      {tv && !(showImage && loaded === url) && <span className="m-cover-name">{name}</span>}
      {showImage && (
        <img ref={img} className="m-cover-img" src={url} alt="" loading="lazy" decoding="async" draggable={false} data-loaded={loaded === url} onLoad={() => setLoaded(url)} onError={() => setFailed(url)} />
      )}
    </span>
  );
}
