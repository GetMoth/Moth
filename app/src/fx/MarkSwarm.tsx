import { useEffect, useRef } from "react";
import { MKP } from "../brand/mark";
import { IDLE_FRAME_MS, idleLayer, igniteOne, launch, place, settleAt, sparkDue } from "./dotMotion";
import { context2d, createLoop, observeSize } from "./loop";
import { baseAlpha, drawPoint, makeSprites, twinkle, type MarkPalette, type Point } from "./markSprites";
import { useMarkPalette } from "./glow";
import { TIER_POINTS, usePerfTier, usePowerSaving, type PerfTier } from "./perf";
import { useReducedMotion } from "./useReducedMotion";
import { t } from "../i18n/t";

export type MarkSwarmProps = {
  gap?: number;
  inset?: number;
  /** The splash: plays even before the new window has focus. */
  intro?: boolean;
};

const VW = 961;
const VH = 933;

function samplePoints(o: CanvasRenderingContext2D, W: number, gap: number, inset: number, rebuilt: boolean): Point[] {
  const pH = new Path2D(MKP.head);
  const pW = new Path2D(MKP.wings);
  const pB = new Path2D(MKP.btns);
  const sc = (W * (1 - 2 * inset)) / VW;
  const ox = (W - VW * sc) / 2;
  const oy = (W - VH * sc) / 2;
  const step = gap / sc;
  const rh = step * 0.866;
  const pts: Point[] = [];
  let row = 0;
  for (let y = rh / 2; y < VH; y += rh, row++) {
    for (let x = (row % 2 ? step / 2 : 0) + step / 4; x < VW; x += step) {
      const b = o.isPointInPath(pB, x, y);
      if (!b && !o.isPointInPath(pH, x, y) && !o.isPointInPath(pW, x, y, "evenodd")) continue;
      const q: Point = {
        hx: ox + (x + (Math.random() - 0.5) * step * 0.16) * sc,
        hy: oy + (y + (Math.random() - 0.5) * step * 0.16) * sc,
        sx: 0, sy: 0, del: 0, b, f: y / VH, ph: Math.random() * 9, bend: (Math.random() - 0.5) * W * 0.35, ex: 0, er: 0, ed: 1,
      };
      launch(q, W);
      if (rebuilt) q.del = -9;
      pts.push(q);
    }
  }
  return pts;
}

type Surfaces = { cv: HTMLCanvasElement; host: HTMLElement; ctx: CanvasRenderingContext2D; o: CanvasRenderingContext2D };

function surfacesFor(cv: HTMLCanvasElement | null): Surfaces | null {
  const host = cv?.parentElement;
  const ctx = cv ? context2d(cv) : null;
  const oc = document.createElement("canvas");
  oc.width = VW;
  oc.height = VH;
  const o = context2d(oc);
  if (!cv || !host || !ctx || !o || typeof Path2D === "undefined") return null;
  return { cv, host, ctx, o };
}

function startSwarm({ cv, host, ctx, o }: Surfaces, gap: number, inset: number, still: boolean, tier: PerfTier, intro: boolean, pal: MarkPalette): () => void {
  const dpr = Math.min(2, window.devicePixelRatio || 1);
  const thin = TIER_POINTS[tier] < 1;
  const R = gap * 0.34 * (thin ? 1.35 : 1);
  const sprites = makeSprites(R, dpr, pal.colour, pal.btn);
  const idle = idleLayer(sprites, dpr);
  let W = 0;
  let pts: Point[] = [];
  let t0 = 0;
  let last = 0;
  let built = false;
  let settled = 0;

  const render = (s: number, dt: number) => {
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, W, W);
    ctx.globalCompositeOperation = "lighter";
    const settledNow = !still && s > settled;
    if (!settledNow && idle.baked()) idle.reset();
    if (settledNow && !idle.baked()) idle.bake(pts, W, s);
    const lit = sparkDue(still, s, pts.length, dt) ? igniteOne(pts, s, W) : null;
    if (settledNow) {
      if (lit) idle.lift(lit, s);
      idle.frame(ctx, W, s);
      return;
    }
    for (const q of pts) {
      const [x, y] = place(q, s, still);
      drawPoint(ctx, sprites, q, x, y, baseAlpha(q) * twinkle(q, s), q.b || q.ex !== 0);
    }
    ctx.globalAlpha = 1;
  };

  const build = () => {
    const nw = Math.max(24, Math.round(host.getBoundingClientRect().width));
    if (nw === W && built) return;
    W = nw;
    cv.width = W * dpr;
    cv.height = W * dpr;
    cv.style.width = `${W}px`;
    cv.style.height = `${W}px`;
    pts = samplePoints(o, W, gap, inset, built);
    if (thin) pts = pts.filter((_, i) => i % 2 === 0);
    settled = settleAt(pts);
    idle.reset();
    built = true;
    if (still) render(9, 0);
  };
  build();
  const stopSize = observeSize(host, build);
  if (still) return stopSize;

  const loop = createLoop(
    cv,
    (t) => {
      if (!t0) t0 = t;
      const s = (t - t0) / 1000;
      if (s > settled && last && t - last < IDLE_FRAME_MS) return;
      const dt = last ? Math.min(0.05, (t - last) / 1000) : 0;
      last = t;
      render(s, dt);
    },
    () => {
      last = 0;
    },
    { whileAway: intro },
  );
  cv.onclick = () => {
    t0 = 0;
    for (const q of pts) launch(q, W);
    settled = settleAt(pts);
    idle.reset();
  };
  const kick = setTimeout(() => {
    if (!t0) render(9, 0);
  }, 350);
  return () => {
    clearTimeout(kick);
    cv.onclick = null;
    loop.dispose();
    stopSize();
  };
}

export function MarkSwarm({ gap = 6, inset = 0.1, intro = false }: MarkSwarmProps) {
  const ref = useRef<HTMLCanvasElement>(null);
  const reduced = useReducedMotion();
  const tier = usePerfTier();
  const saving = usePowerSaving();
  const still = reduced || tier === "lite" || saving;
  const pal = useMarkPalette();

  useEffect(() => {
    const surfaces = surfacesFor(ref.current);
    return surfaces ? startSwarm(surfaces, gap, inset, still, tier, intro, pal) : undefined;
  }, [gap, inset, still, tier, intro, pal]);

  return <canvas ref={ref} role="img" aria-label={t("Moth mark made of moths")} style={{ display: "block", cursor: still ? undefined : "pointer" }} />;
}
