import { useEffect, useRef, useState, useSyncExternalStore, type CSSProperties } from "react";
import { CoverArt } from "../../components/CoverArt";
import { coverFailed, coverUrl } from "../../components/coverImage";
import { MothSwarm } from "../../fx";
import type { FirstRunCoverLight } from "../../bindings/FirstRunCoverLight";
import { coverFilter, wallLayout } from "./fieldLayout";

export type CoverFieldProps = { covers: readonly FirstRunCoverLight[]; hero?: string | null; className?: string; step?: number };

/** One cover of the field; the hero keeps the single swarm behind it. */
export function FieldCover({ cover, hero, delay }: { cover: FirstRunCoverLight; hero: boolean; delay: number }) {
  return (
    <span className="fr-cv" data-hero={hero || undefined} data-lit={cover.lit} style={{ animationDelay: `${delay}ms` }}>
      {hero && (
        <>
          <span className="fr-cv-glow" aria-hidden="true" />
          <MothSwarm n={11} size={1.4} pad={34} behind over />
        </>
      )}
      <span className="fr-cv-art">
        <CoverArt name={cover.name} appid={cover.appid} filter={coverFilter(cover)} />
      </span>
    </span>
  );
}

/** The tilted field the import fills: covers arrive in order, lit by hours, unstarted ones stay dim. */
export function CoverField({ covers, hero = null, className, step = 14 }: CoverFieldProps) {
  return (
    <div className={className ?? "fr-grid"} aria-hidden="true">
      {covers.map((c, i) => (
        <FieldCover key={c.appid} cover={c} hero={c.appid === hero} delay={Math.min(i * step, 900)} />
      ))}
    </div>
  );
}

/** The real cover, kept invisible over the placeholder until the file has loaded, then developed in. */
function RealCover({ cover, width }: { cover: FirstRunCoverLight; width: number }) {
  const url = coverUrl(cover.appid, width > 120 ? 480 : 240);
  const [loaded, setLoaded] = useState<string | null>(null);
  const img = useRef<HTMLImageElement>(null);
  useEffect(() => {
    const el = img.current;
    if (el && url && el.complete && el.naturalWidth > 0) setLoaded(url);
  }, [url]);
  if (!url) return null;
  const on = loaded === url;
  return (
    <span className="fr-cv-real" data-in={on || undefined}>
      <span className="m-cover-art" style={{ filter: coverFilter(cover) }}>
        <img ref={img} className="m-cover-img" src={url} alt="" decoding="async" draggable={false} data-loaded={on} onLoad={() => setLoaded(url)} onError={() => coverFailed(url)} />
      </span>
    </span>
  );
}

function WallCover({ cover, hero, delay, width }: { cover: FirstRunCoverLight; hero: boolean; delay: number; width: number }) {
  return (
    <span className="fr-cv" data-hero={hero || undefined} data-lit={cover.lit} style={{ animationDelay: `${delay}ms` }}>
      {hero && (
        <>
          <span className="fr-cv-glow" aria-hidden="true" />
          <MothSwarm n={11} size={1.4} pad={34} behind over />
        </>
      )}
      <span className="fr-cv-art">
        <CoverArt name={cover.name} filter={`${coverFilter(cover)} saturate(0.4)`} />
        <RealCover cover={cover} width={width} />
      </span>
    </span>
  );
}

function subscribe(notify: () => void) {
  window.addEventListener("resize", notify);
  return () => window.removeEventListener("resize", notify);
}

const windowSize = () => `${window.innerWidth}x${window.innerHeight}`;

/** The window's size, read again on every resize. */
function useWindowSize(): { w: number; h: number } {
  const [w = 1440, h = 900] = useSyncExternalStore(subscribe, windowSize, () => "1440x900").split("x").map(Number);
  return { w, h };
}

/** Lighting's wall: sized to the library and the window, covers kept in place as more arrive, each one developing in when its file loads. */
export function CoverWall({ covers, hero }: { covers: readonly FirstRunCoverLight[]; hero: string | null }) {
  const { w, h } = useWindowSize();
  const at = wallLayout(covers.length, w, h);
  const style = { "--cv-w": `${at.width}px`, gridTemplateColumns: `repeat(${at.cols}, var(--cv-w))`, insetInlineStart: at.left, top: at.top } as CSSProperties;
  return (
    <div className="fr-lgrid" data-small={at.small || undefined} style={style} aria-hidden="true">
      {covers.map((c, i) => (
        <WallCover key={c.appid} cover={c} hero={c.appid === hero} delay={Math.min(i * 18, 1100)} width={at.width} />
      ))}
    </div>
  );
}
