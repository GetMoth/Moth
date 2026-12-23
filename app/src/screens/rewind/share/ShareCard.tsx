import { useEffect, useRef, useState, type CSSProperties, type RefObject } from "react";
import type { CoverRef } from "../../../bindings/CoverRef";
import type { ShareLead } from "../../../bindings/ShareLead";
import { coverImage, useCoverUrlsVersion } from "../../../components/coverImage";
import { Icon } from "../../../components/Icon";
import { MothSwarm, useReducedMotion } from "../../../fx";
import { LogoMark } from "../../../shell/LogoMark";
import { useThemeSpec } from "../../../themes";
import { ADDRESS, decoSeed, speckZone } from "./canvas";
import { drawDeco } from "./deco";
import { cardSize } from "./draw";
import { SHAPE_SPECS, cardBackground, shownStats, statColumns, cardStyle, leadSize, stopsCss, type CardStyle, type Look, type Shape, type Theme } from "./theme";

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
  narrow: boolean;
};

function Mosaic({ covers, marks, shape, row }: { covers: CoverRef[]; marks: number[]; shape: Shape; row: boolean }) {
  useCoverUrlsVersion();
  return (
    <div className="rw-card-mosaic" data-row={row} style={{ flex: `0 ${shape === "wide" ? 0 : 1} ${SHAPE_SPECS[shape].mosaic * 100}%` }}>
      <div className="rw-card-grid">
        {covers.slice(0, 9).map((c, i) => (
          <span key={c.appid} data-finished={marks.includes(i) || undefined} style={{ backgroundImage: coverImage(c.name, c.appid) }} />
        ))}
      </div>
    </div>
  );
}

function Face({ name, handle, showName, period, lead, shape, narrow, theme }: Omit<ShareCardProps, "mosaic" | "marks" | "look"> & { theme: Theme }) {
  const big = { fontSize: leadSize(lead.key, shape, narrow), backgroundImage: `linear-gradient(180deg,${stopsCss(theme.text)})` };
  return (
    <div className="rw-card-face" style={shape === "wide" ? { gap: 8 } : { flex: "1 0 auto" }}>
      <div className="rw-card-head">
        <LogoMark size={20} />
        <span>{ADDRESS}</span>
        <span>{period}</span>
      </div>
      {showName && (
        <div className="rw-card-id">
          <span>{name}</span>
          {handle && <span>{`@${handle}`}</span>}
        </div>
      )}
      <div className="rw-card-lead">
        <span>{lead.kicker}</span>
        <span className="rw-card-big" style={big}>
          {lead.big}
        </span>
        <span>{lead.sub}</span>
      </div>
      <div className="rw-card-stats" style={{ gridTemplateColumns: `repeat(${statColumns(shownStats(lead.stats.length, shape))}, minmax(0, 1fr))` }}>
        {lead.stats.slice(0, shownStats(lead.stats.length, shape)).map((s) => (
          <span key={s.label}>
            <span>{s.value}</span>
            <span>{s.label}</span>
          </span>
        ))}
      </div>
      <div className="rw-card-foot">
        <Icon name="moon-stars" />
        <span>{lead.footer}</span>
      </div>
    </div>
  );
}

/** The card's effect, drawn by the same code as the saved image, scaled from the card's own units to the preview's size. */
function DecoCanvas({ style, styleId, look, shape, period, big }: { style: CardStyle; styleId: string; look: Look; shape: Shape; period: string; big: string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const cv = ref.current;
    const ctx = cv?.getContext("2d");
    if (!cv || !ctx) return;
    const { w, h } = cardSize(shape);
    const paint = () => {
      const scale = cv.offsetWidth / (w - 4);
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      if (!scale) return;
      cv.width = Math.round(cv.offsetWidth * dpr);
      cv.height = Math.round(cv.offsetHeight * dpr);
      ctx.setTransform(scale * dpr, 0, 0, scale * dpr, -2 * scale * dpr, -2 * scale * dpr);
      ctx.clearRect(0, 0, w, h);
      const m = cv.parentElement?.querySelector<HTMLElement>(".rw-card-mosaic");
      const box = m ? speckZone({ x: 2 + m.offsetLeft / scale, y: 2 + m.offsetTop / scale, w: m.offsetWidth / scale, h: m.offsetHeight / scale }, shape) : { x: 2, y: 2, w: w - 4, h: h - 4 };
      drawDeco(ctx, style.deco, box, Math.max(0, style.radius - 2), decoSeed({ style: styleId, look, shape, period }));
    };
    paint();
    const ro = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(paint);
    ro?.observe(cv);
    let live = true;
    void document.fonts?.ready.then(() => live && paint());
    const pop = cv.closest(".rw-pop");
    pop?.addEventListener("animationend", paint);
    return () => {
      live = false;
      ro?.disconnect();
      pop?.removeEventListener("animationend", paint);
    };
  }, [style, styleId, look, shape, period, big]);
  return <canvas ref={ref} aria-hidden="true" className="rw-card-deco" />;
}

/** How much a fixed-width card must shrink to fit its holder; 1 when it fits or when off. */
function useFit(ref: RefObject<HTMLElement | null>, width: number, on: boolean): number {
  const [k, setK] = useState(1);
  useEffect(() => {
    const holder = ref.current?.parentElement;
    if (!on || !holder) {
      setK(1);
      return;
    }
    const fit = () => setK(Math.min(1, holder.clientWidth / width));
    fit();
    const ro = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(fit);
    ro?.observe(holder);
    return () => ro?.disconnect();
  }, [ref, width, on]);
  return k;
}

export function ShareCard(props: ShareCardProps) {
  const { look, shape, mosaic, marks, narrow, period } = props;
  const still = useReducedMotion();
  const { id: styleId, rewindFx } = useThemeSpec();
  const framed = rewindFx === "frame";
  const style = cardStyle(styleId);
  const row = shape === "wide";
  const theme = style.looks[look];
  const spec = SHAPE_SPECS[shape];
  const card = useRef<HTMLDivElement>(null);
  const zoom = useFit(card, spec.width, row);
  const ink = { "--c-text": style.ink.text, "--p-mist-17": style.ink.dim, "--p-mist-16": style.ink.faint, "--c-amber-light": style.ink.accent };
  const frame = { width: spec.width, ...(row && { maxWidth: "none", zoom }), aspectRatio: String(spec.ratio), backgroundImage: `linear-gradient(140deg,${stopsCss(theme.border)})`, boxShadow: theme.shadow, borderRadius: style.radius, ...ink } as CSSProperties;
  const inner = { backgroundColor: theme.base, backgroundImage: cardBackground(theme), flexDirection: row ? "row-reverse" : "column", borderRadius: Math.max(0, style.radius - 2) } as CSSProperties;
  return (
    <div ref={card} className="rw-card" data-shape={shape} data-look={look} data-style={styleId} style={frame}>
      {!still && !framed && <MothSwarm pad={40} n={14} size={1.5} behind />}
      <div className="rw-card-inner" style={inner}>
        <span aria-hidden="true" className="rw-card-sweep" />
        {mosaic.length > 0 && <Mosaic covers={mosaic} marks={marks} shape={shape} row={row} />}
        <DecoCanvas style={style} styleId={styleId} look={look} shape={shape} period={period} big={`${props.lead.big}|${props.showName}|${narrow}`} />
        <Face {...props} theme={theme} />
      </div>
    </div>
  );
}
