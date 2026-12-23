import { useEffect, useMemo, useRef, type CSSProperties } from "react";
import type { CoverRef } from "../../../bindings/CoverRef";
import type { ShareLead } from "../../../bindings/ShareLead";
import { coverUrl, useCoverUrlsVersion } from "../../../components/coverImage";
import { MothSwarm, useReducedMotion } from "../../../fx";
import { useThemeSpec } from "../../../themes";
import { browserDeps } from "./browser";
import { drawShareCard, type ShareSpec } from "./canvas";
import { loadCover, placeholderUrl, type PictureLoader } from "./covers";
import { cardSize } from "./draw";
import { SHAPE_SPECS, cardStyle, shownStats, type Look, type Shape } from "./theme";

export type ShareCardProps = {
  name: string;
  handle: string | null;
  showName: boolean;
  period: string;
  lead: ShareLead;
  look: Look;
  shape: Shape;
  mosaic: CoverRef[];
  marks: number[];
};

/** The preview may show any address the app knows, a remote cover included; the saved image never does. */
const loadPreviewPicture: PictureLoader = (url) =>
  new Promise((resolve) => {
    const img = new Image();
    img.onload = () => resolve({ source: img, width: img.naturalWidth || 1, height: img.naturalHeight || 1 });
    img.onerror = () => resolve(null);
    img.src = url;
  });

const previewCandidates = (cover: CoverRef) => [coverUrl(cover.appid), placeholderUrl(cover.name)].filter((u): u is string => !!u);

/** The card's words, for the frame's name: what the picture says. */
function cardWords({ name, handle, showName, period, lead, shape }: ShareSpec): string {
  const stats = lead.stats.slice(0, shownStats(lead.stats.length, shape)).map((s) => `${s.value} ${s.label}`);
  return [...(showName ? [name, ...(handle ? [`@${handle}`] : [])] : []), period, lead.kicker, lead.big, lead.sub, ...stats, lead.footer].join(", ");
}

/** The preview is the saved image: the same canvas code draws it, at the card's own units, and the browser scales the canvas as a whole. */
export function ShareCard(props: ShareCardProps) {
  const { look, shape, mosaic, marks, name, handle, showName, period, lead } = props;
  const still = useReducedMotion();
  const { id: styleId, rewindFx } = useThemeSpec();
  const framed = rewindFx === "frame";
  const style = cardStyle(styleId);
  const version = useCoverUrlsVersion();
  const dpr = Math.min(3, Math.max(2, window.devicePixelRatio || 1));
  const spec = useMemo<ShareSpec>(() => ({ name, handle, showName, period, lead, look, shape, mosaic, marks, style: styleId }), [name, handle, showName, period, lead, look, shape, mosaic, marks, styleId]);
  const canvas = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const cv = canvas.current;
    const ctx = cv?.getContext("2d");
    if (!cv || !ctx) return;
    let live = true;
    const paint = async () => {
      const pics = await Promise.all(spec.mosaic.slice(0, 9).map((c) => loadCover(c, loadPreviewPicture, previewCandidates)));
      await browserDeps.fontsReady(JSON.stringify(spec));
      if (!live) return;
      const { w, h } = cardSize(spec.shape);
      cv.width = Math.round(w * dpr);
      cv.height = Math.round(h * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      drawShareCard(ctx, { ...spec, mosaic: spec.mosaic.slice(0, 9) }, pics);
    };
    const again = () => void paint();
    void paint();
    document.fonts?.addEventListener("loadingdone", again);
    return () => {
      live = false;
      document.fonts?.removeEventListener("loadingdone", again);
    };
  }, [spec, version, dpr]);

  const { w, h } = cardSize(shape);
  const ink = { "--c-text": style.ink.text, "--p-mist-17": style.ink.dim, "--p-mist-16": style.ink.faint, "--c-amber-light": style.ink.accent };
  const frame = { width: SHAPE_SPECS[shape].width, aspectRatio: `${w} / ${h}`, boxShadow: style.looks[look].shadow, borderRadius: style.radius, ...ink } as CSSProperties;
  return (
    <div className="rw-card" role="img" aria-label={cardWords(spec)} data-shape={shape} data-look={look} data-style={styleId} style={frame}>
      {!still && !framed && <MothSwarm pad={40} n={14} size={1.5} behind />}
      <canvas ref={canvas} aria-hidden="true" className="rw-card-canvas" />
      <div className="rw-card-inner" style={{ borderRadius: Math.max(0, style.radius - 2) }}>
        <span aria-hidden="true" className="rw-card-sweep" />
      </div>
    </div>
  );
}
