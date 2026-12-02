import { useEffect, useRef } from "react";
import { TAU, context2d, createLoop, halfRate, observeSize } from "./loop";
import { TIER_POINTS, usePerfTier, usePowerSaving } from "./perf";
import { useReducedMotion } from "./useReducedMotion";
import { useSpeckColor } from "./glow";
import { useThemeSpec } from "../themes";

type Speck = { x: number; y: number; v: number; p: number; s: number };

const STILL_AT = 3;

function speck(): Speck {
  return { x: Math.random(), y: Math.random(), v: 0.004 + Math.random() * 0.01, p: Math.random() * 6.28, s: 0.6 + Math.random() * 1.2 };
}

/** Squares the last frame drew, so a frame clears only those instead of the whole screen. */
type Dirty = number[][];

function clear(ctx: CanvasRenderingContext2D, w: number, h: number, dirty: Dirty | null) {
  if (!dirty) ctx.clearRect(0, 0, w, h);
  else for (const [x, y, s] of dirty) ctx.clearRect(x! - s! - 1, y! - s! - 1, 2 * s! + 2, 2 * s! + 2);
}

function pull(ctx: CanvasRenderingContext2D, w: number, h: number, specks: Speck[], t: number, dirty: Dirty | null): Dirty {
  clear(ctx, w, h, dirty);
  const out: Dirty = [];
  ctx.fillStyle = "#c8c8d2";
  const reach = Math.hypot(w, h) / 2;
  for (const q of specks) {
    const d = 1 - ((((q.y + t * q.v * 2.5) % 1) + 1) % 1);
    const a = q.p + d * 0.6;
    ctx.globalAlpha = 0.5 * Math.min(1, d * 4) * Math.min(1, (1 - d) * 6);
    const [x, y, r] = [w / 2 + Math.cos(a) * d * reach, h / 2 + Math.sin(a) * d * reach * 0.7, q.s * (0.4 + d * 0.6)];
    ctx.beginPath();
    ctx.arc(x, y, r, 0, TAU);
    ctx.fill();
    out.push([x, y, r]);
  }
  ctx.globalAlpha = 1;
  return out;
}

function paint(ctx: CanvasRenderingContext2D, w: number, h: number, specks: Speck[], t: number, color: string, voidPull: boolean, snow: boolean, dirty: Dirty | null): Dirty {
  if (voidPull) return pull(ctx, w, h, specks, t, dirty);
  clear(ctx, w, h, dirty);
  const out: Dirty = [];
  ctx.fillStyle = color;
  for (const q of specks) {
    const y = (((q.y - t * q.v) % 1) + 1) % 1;
    const x = q.x + Math.sin(t * 0.4 + q.p) * 0.01;
    const r = snow ? q.s * 1.45 : q.s;
    ctx.globalAlpha = snow ? 0.5 + 0.45 * Math.sin(t + q.p) ** 2 : 0.25 + 0.35 * Math.sin(t + q.p) ** 2;
    ctx.beginPath();
    ctx.arc(x * w, y * h, r, 0, TAU);
    ctx.fill();
    out.push([x * w, y * h, r]);
  }
  ctx.globalAlpha = 1;
  return out;
}

/** Slow drifting specks for a large dark ground; in Void they are pulled in to the centre and vanish; in Christmas they are brighter, larger snow; "none" (CRT) draws nothing. Lite effects and reduced motion keep one still frame; balanced keeps half the specks. `after` holds the specks back (in ms) and fades them in, so they don't compete with an effect that is busiest at first. */
export function Dust({ n = 40, after = 0 }: { n?: number; after?: number }) {
  const tier = usePerfTier();
  const color = useSpeckColor();
  const dust = useThemeSpec().dust;
  const voidPull = dust === "pull";
  const snow = dust === "snow";
  const motionOff = useReducedMotion();
  const saving = usePowerSaving();
  const reduced = motionOff || saving;
  const ref = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const cv = ref.current;
    const ctx = cv ? context2d(cv) : null;
    if (!cv || !ctx) return;
    let dpr = Math.min(2, window.devicePixelRatio || 1);
    let dirty: Dirty | null = null;
    const frozen = reduced || tier === "lite";
    const specks = Array.from({ length: Math.max(1, Math.round(n * TIER_POINTS[tier])) }, speck);
    let W = 0;
    let H = 0;
    const fit = () => {
      W = cv.offsetWidth;
      H = cv.offsetHeight;
      if (!W || !H) return;
      dpr = W * H > 500_000 ? 1 : Math.min(2, window.devicePixelRatio || 1);
      dirty = null;
      cv.width = Math.round(W * dpr);
      cv.height = Math.round(H * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      if (frozen) paint(ctx, W, H, specks, STILL_AT, color, voidPull, snow, null);
    };
    let stopSize = () => undefined as void;
    let loop: { dispose: () => void } | null = null;
    const go = () => {
      fit();
      cv.style.opacity = "1";
      stopSize = observeSize(cv, fit);
      const due = halfRate();
      if (!frozen) loop = createLoop(cv, (t) => {
        if (W && H && due(t)) dirty = paint(ctx, W, H, specks, t / 1000, color, voidPull, snow, dirty);
      });
    };
    const wait = after > 0 && !frozen ? window.setTimeout(go, after) : 0;
    if (wait) {
      cv.width = 0;
      cv.height = 0;
      cv.style.opacity = "0";
    } else go();
    return () => {
      window.clearTimeout(wait);
      loop?.dispose();
      stopSize();
    };
  }, [n, after, tier, reduced, color, voidPull, snow]);

  if (dust === "none") return null;
  return <canvas ref={ref} data-fx="dust" aria-hidden="true" style={{ position: "absolute", inset: 0, width: "100%", height: "100%", pointerEvents: "none", zIndex: -1, transition: "opacity 1.2s ease" }} />;
}
