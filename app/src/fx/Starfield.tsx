import { useEffect, useRef } from "react";
import { TAU, context2d, createLoop, observeSize } from "./loop";
import { TIER_POINTS, usePerfTier, usePowerSaving } from "./perf";
import { useReducedMotion } from "./useReducedMotion";

type Star = { x: number; y: number; r: number; a: number; p: number; f: number; c: string; d: number };

const STILL_AT = 2;

/** `colors[0]` is the rare bright star; the rest are the field. */
function star(colors: readonly string[]): Star {
  const lit = Math.random() < 0.06;
  const pool = colors.length > 1 ? colors.slice(1) : colors;
  return {
    x: Math.random(),
    y: Math.random(),
    r: lit ? 1.4 + Math.random() * 1.2 : 0.4 + Math.random() * 0.9,
    a: lit ? 0.9 : 0.25 + Math.random() * 0.55,
    p: Math.random() * TAU,
    f: 0.4 + Math.random() * 1.6,
    c: lit ? colors[0]! : pool[Math.floor(Math.random() * pool.length)]!,
    d: 0.002 + Math.random() * 0.006,
  };
}

function paint(ctx: CanvasRenderingContext2D, w: number, h: number, stars: Star[], t: number) {
  ctx.clearRect(0, 0, w, h);
  for (const s of stars) {
    const x = (((s.x + t * s.d) % 1) + 1) % 1;
    const tw = 0.55 + 0.45 * Math.sin(t * s.f + s.p);
    ctx.globalAlpha = s.a * tw;
    ctx.fillStyle = `rgb(${s.c})`;
    ctx.beginPath();
    ctx.arc(x * w, s.y * h, s.r, 0, TAU);
    ctx.fill();
    if (s.r > 1.3) {
      ctx.globalAlpha = s.a * tw * 0.18;
      ctx.beginPath();
      ctx.arc(x * w, s.y * h, s.r * 4, 0, TAU);
      ctx.fill();
    }
  }
  ctx.globalAlpha = 1;
}

/** A slowly turning field of twinkling stars filling its parent, for themes whose Rewind is set in space. Lite effects, power saving and reduced motion keep one still frame. */
export function Starfield({ colors, n = 220 }: { colors: readonly string[]; n?: number }) {
  const tier = usePerfTier();
  const motionOff = useReducedMotion();
  const saving = usePowerSaving();
  const reduced = motionOff || saving;
  const ref = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const cv = ref.current;
    const ctx = cv ? context2d(cv) : null;
    if (!cv || !ctx) return;
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const frozen = reduced || tier === "lite";
    const stars = Array.from({ length: Math.max(1, Math.round(n * TIER_POINTS[tier])) }, () => star(colors));
    let W = 0;
    let H = 0;
    const fit = () => {
      W = cv.offsetWidth;
      H = cv.offsetHeight;
      if (!W || !H) return;
      cv.width = Math.round(W * dpr);
      cv.height = Math.round(H * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      if (frozen) paint(ctx, W, H, stars, STILL_AT);
    };
    fit();
    const stopSize = observeSize(cv, fit);
    if (frozen) return stopSize;
    const loop = createLoop(cv, (t) => {
      if (W && H) paint(ctx, W, H, stars, t / 1000);
    });
    return () => {
      loop.dispose();
      stopSize();
    };
  }, [n, tier, reduced, colors]);

  return <canvas ref={ref} aria-hidden="true" data-fx="stars" style={{ position: "absolute", inset: 0, width: "100%", height: "100%", pointerEvents: "none", zIndex: -1 }} />;
}
