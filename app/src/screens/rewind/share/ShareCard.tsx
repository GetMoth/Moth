import { useEffect, useRef, type CSSProperties } from "react";
import type { CoverRef } from "../../../bindings/CoverRef";
import type { ShareLead } from "../../../bindings/ShareLead";
import { coverImage } from "../../../components/coverImage";
import { Icon } from "../../../components/Icon";
import { MothSwarm, useReducedMotion } from "../../../fx";
import { LogoMark } from "../../../shell/LogoMark";
import { useThemeSpec } from "../../../themes";
import { decoSeed } from "./canvas";
import { drawDeco, drawHorizonRing } from "./deco";
import { cardSize } from "./draw";
import { SHAPE_SPECS, cardBackground, cardStyle, leadSize, stopsCss, type CardStyle, type Look, type Shape, type Theme } from "./theme";

export type ShareCardProps = {
  name: string;
  handle: string | null;
  showName: boolean;
  period: string;
  lead: ShareLead;
  look: Look;
  shape: Shape;
  mosaic: CoverRef[];
  narrow: boolean;
};

function Mosaic({ covers, shape, row, base }: { covers: CoverRef[]; shape: Shape; row: boolean; base: string }) {
  const fade = row ? `linear-gradient(90deg,${base} 0%,rgba(0,0,0,0) 60%)` : `linear-gradient(180deg,rgba(0,0,0,0) 30%,${base} 100%)`;
  return (
    <div className="rw-card-mosaic" style={{ flex: `0 0 ${SHAPE_SPECS[shape].mosaic * 100}%` }}>
      <div className="rw-card-grid">
        {covers.slice(0, 9).map((c) => (
          <span key={c.appid} style={{ backgroundImage: coverImage(c.name, c.appid) }} />
        ))}
      </div>
      <div className="rw-card-fade" style={{ backgroundImage: fade }} />
    </div>
  );
}

function Face({ name, handle, showName, period, lead, shape, narrow, theme }: Omit<ShareCardProps, "mosaic" | "look"> & { theme: Theme }) {
  const big = { fontSize: leadSize(lead.key, shape, narrow), backgroundImage: `linear-gradient(180deg,${stopsCss(theme.text)})` };
  return (
    <div className="rw-card-face">
      <div className="rw-card-head">
        <LogoMark size={20} />
        <span>moth</span>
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
      <div className="rw-card-stats">
        {lead.stats.slice(0, SHAPE_SPECS[shape].stats).map((s) => (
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
      const shown = cv.getBoundingClientRect().width;
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      if (!scale) return;
      cv.width = Math.round(cv.offsetWidth * dpr);
      cv.height = Math.round(cv.offsetHeight * dpr);
      ctx.setTransform(scale * dpr, 0, 0, scale * dpr, -2 * scale * dpr, -2 * scale * dpr);
      ctx.clearRect(0, 0, w, h);
      drawDeco(ctx, style.deco, { x: 2, y: 2, w: w - 4, h: h - 4 }, Math.max(0, style.radius - 2), decoSeed({ style: styleId, look, shape, period }));
      const lead = cv.parentElement?.querySelector<HTMLElement>(".rw-card-big");
      if (style.deco === "horizon" && lead) {
        const a = lead.getBoundingClientRect();
        const c = cv.getBoundingClientRect();
        const k = shown ? (w - 4) / shown : 1 / scale;
        const span = document.createRange();
        span.selectNodeContents(lead);
        const text = span.getBoundingClientRect();
        drawHorizonRing(ctx, { x: 2 + (text.left - c.left) * k, y: 2 + (a.top - c.top) * k, w: text.width * k, h: a.height * k });
      }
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

export function ShareCard(props: ShareCardProps) {
  const { look, shape, mosaic, narrow, period } = props;
  const still = useReducedMotion();
  const { id: styleId, rewindFx } = useThemeSpec();
  const framed = rewindFx === "frame";
  const style = cardStyle(styleId);
  const row = shape === "wide" && !narrow;
  const theme = style.looks[look];
  const spec = SHAPE_SPECS[shape];
  const ink = { "--c-text": style.ink.text, "--p-mist-17": style.ink.dim, "--p-mist-16": style.ink.faint, "--c-amber-light": style.ink.accent };
  const frame = { width: spec.width, aspectRatio: String(spec.ratio), backgroundImage: `linear-gradient(140deg,${stopsCss(theme.border)})`, boxShadow: theme.shadow, borderRadius: style.radius, ...ink } as CSSProperties;
  const inner = { backgroundColor: theme.base, backgroundImage: cardBackground(theme), flexDirection: row ? "row-reverse" : "column", borderRadius: Math.max(0, style.radius - 2) } as CSSProperties;
  return (
    <div className="rw-card" data-shape={shape} data-look={look} data-style={styleId} style={frame}>
      {!still && !framed && <MothSwarm pad={40} n={14} size={1.5} behind />}
      <div className="rw-card-inner" style={inner}>
        <span aria-hidden="true" className="rw-card-sweep" />
        {mosaic.length > 0 && <Mosaic covers={mosaic} shape={shape} row={row} base={theme.base} />}
        <DecoCanvas style={style} styleId={styleId} look={look} shape={shape} period={period} big={`${props.lead.big}|${props.showName}|${narrow}`} />
        <Face {...props} theme={theme} />
      </div>
    </div>
  );
}
