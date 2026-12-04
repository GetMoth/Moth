import { useEffect, useRef, useState, useSyncExternalStore, type CSSProperties, type ReactNode } from "react";
import { CoverArt } from "../../components/CoverArt";
import { coverFailed, coverUrl } from "../../components/coverImage";
import { MothSwarm } from "../../fx";
import type { FirstRunCoverLight } from "../../bindings/FirstRunCoverLight";
import { coverFilter, wallLayout } from "./fieldLayout";

/** One cover's frame; the hero keeps the single swarm behind it. */
function Frame({ cover, hero, delay, children }: { cover: FirstRunCoverLight; hero: boolean; delay: number; children: ReactNode }) {
  return (
    <span className="fr-cv" data-hero={hero || undefined} data-lit={cover.lit} style={{ animationDelay: `${delay}ms` }}>
      {hero && (
        <>
          <span className="fr-cv-glow" aria-hidden="true" />
          <MothSwarm n={11} size={1.4} pad={34} behind over />
        </>
      )}
      <span className="fr-cv-art">{children}</span>
    </span>
  );
}

/** The tilted field behind Evenings: covers arrive in order, lit by hours, unstarted ones stay dim. */
export function CoverField({ covers }: { covers: readonly FirstRunCoverLight[] }) {
  return (
    <div className="fr-grid" aria-hidden="true">
      {covers.map((c, i) => (
        <Frame key={c.appid} cover={c} hero={false} delay={Math.min(i * 14, 900)}>
          <CoverArt name={c.name} appid={c.appid} filter={coverFilter(c)} />
        </Frame>
      ))}
    </div>
  );
}

/** The real cover, kept invisible over the placeholder until the file has loaded, then developed in. */
function RealCover({ cover, width }: { cover: FirstRunCoverLight; width: number }) {
  const url = coverUrl(cover.appid, width > 120 ? 480 : 240);
  const [on, setOn] = useState(false);
  const img = useRef<HTMLImageElement>(null);
  useEffect(() => {
    const el = img.current;
    if (el && url && el.complete && el.naturalWidth > 0) setOn(true);
  }, [url]);
  if (!url) return null;
  return (
    <span className="fr-cv-real" data-in={on || undefined}>
      <span className="m-cover-art" style={{ filter: coverFilter(cover) }}>
        <img ref={img} className="m-cover-img" src={url} alt="" decoding="async" draggable={false} data-loaded={on} onLoad={() => setOn(true)} onError={() => coverFailed(url)} />
      </span>
    </span>
  );
}

function WallCover({ cover, hero, delay, width }: { cover: FirstRunCoverLight; hero: boolean; delay: number; width: number }) {
  return (
    <Frame cover={cover} hero={hero} delay={delay}>
      <CoverArt name={cover.name} filter={`${coverFilter(cover)} saturate(0.4)`} />
      <RealCover cover={cover} width={width} />
    </Frame>
  );
}

function subscribe(notify: () => void) {
  window.addEventListener("resize", notify);
  const zoom = new MutationObserver(notify);
  zoom.observe(document.documentElement, { attributes: true, attributeFilter: ["style"] });
  return () => {
    window.removeEventListener("resize", notify);
    zoom.disconnect();
  };
}

const uiZoom = () => Number.parseFloat(document.documentElement.style.getPropertyValue("--ui-zoom")) || 1;

const windowSize = () => {
  const z = uiZoom();
  return `${window.innerWidth / z}x${window.innerHeight / z}`;
};

/** The window's size in the page's own pixels (the shell zooms the whole page by `--ui-zoom`), read again on every resize or zoom change. */
export function useWindowSize(): { w: number; h: number } {
  const [w = 1440, h = 900] = useSyncExternalStore(subscribe, windowSize, () => "1440x900").split("x").map(Number);
  return { w, h };
}

/** Lighting's wall: sized to the library and the window, covers kept in place as more arrive, each one developing in when its file loads. */
export function CoverWall({ covers, hero }: { covers: readonly FirstRunCoverLight[]; hero: string | null }) {
  const { w, h } = useWindowSize();
  const at = wallLayout(covers.length, w, h);
  const style = { "--cv-w": `${at.width}px`, gridTemplateColumns: `repeat(${at.cols}, var(--cv-w))`, insetInlineStart: at.left, top: at.top, transformOrigin: at.origin === null ? undefined : `50% ${at.origin}px` } as CSSProperties;
  return (
    <div className="fr-lgrid" style={style} aria-hidden="true">
      {covers.map((c, i) => (
        <WallCover key={c.appid} cover={c} hero={c.appid === hero} delay={Math.min(i * 18, 1100)} width={at.width} />
      ))}
    </div>
  );
}
