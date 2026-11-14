import { useEffect, useRef } from "react";
import { THEMES, pageTheme } from "../themes";
import { TAU, context2d, createLoop, observeSize } from "./loop";
import { TIER_BURST, usePerfTier, usePowerSaving } from "./perf";
import { useReducedMotion } from "./useReducedMotion";

export type SparkBurstProps = {
  n?: number;
  ox?: number;
  oy?: number;
  onDone?: () => void;
};

const sparkColours = () => pageTheme().sparks;

type Spark = { x: number; y: number; vx: number; vy: number; c: string; s: number; rot: number; vr: number; rect: boolean; life: number };

function makeSparks(n: number, ox: number, oy: number): Spark[] {
  return Array.from({ length: n }, () => {
    const a = Math.random() * TAU;
    const v = 160 + Math.random() * 560;
    return {
      x: ox,
      y: oy,
      vx: Math.cos(a) * v,
      vy: Math.sin(a) * v - 140,
      c: (() => { const c = sparkColours(); return c[Math.floor(Math.random() * c.length)]!; })(),
      s: 1.5 + Math.random() * 3.5,
      rot: Math.random() * 6,
      vr: (Math.random() - 0.5) * 12,
      rect: Math.random() < 0.55,
      life: 1.6 + Math.random() * 1.8,
    };
  });
}

const GLOW_PX = 48;

/** One soft glow per colour, scaled by `drawImage`, instead of a gradient object per spark per frame. */
function glowSprites(): Map<string, HTMLCanvasElement> {
  const map = new Map<string, HTMLCanvasElement>();
  for (const c of new Set(Object.values(THEMES).flatMap((t) => t.sparks))) {
    const cv = document.createElement("canvas");
    cv.width = GLOW_PX;
    cv.height = GLOW_PX;
    const g = context2d(cv);
    if (g) {
      const gr = g.createRadialGradient(GLOW_PX / 2, GLOW_PX / 2, 0, GLOW_PX / 2, GLOW_PX / 2, GLOW_PX / 2);
      gr.addColorStop(0, `rgb(${c})`);
      gr.addColorStop(1, `rgba(${c},0)`);
      g.fillStyle = gr;
      g.fillRect(0, 0, GLOW_PX, GLOW_PX);
    }
    map.set(c, cv);
  }
  return map;
}

function drawSpark(ctx: CanvasRenderingContext2D, glows: Map<string, HTMLCanvasElement>, q: Spark, al: number) {
  ctx.globalAlpha = al;
  if (q.rect) {
    ctx.save();
    ctx.translate(q.x, q.y);
    ctx.rotate(q.rot);
    ctx.fillStyle = `rgb(${q.c})`;
    ctx.fillRect(-q.s, -q.s * 0.4, q.s * 2, q.s * 0.8);
    ctx.restore();
    return;
  }
  const d = q.s * 8;
  ctx.drawImage(glows.get(q.c)!, q.x - d / 2, q.y - d / 2, d, d);
}

function BurstCanvas({ n = 170, ox = 0.4, oy = 0.42, onDone }: SparkBurstProps) {
  const ref = useRef<HTMLCanvasElement>(null);
  const done = useRef(onDone);
  useEffect(() => {
    done.current = onDone;
  });

  useEffect(() => {
    const cv = ref.current;
    const ctx = cv ? context2d(cv) : null;
    if (!cv || !ctx) return;
    const dpr = Math.min(1.5, window.devicePixelRatio || 1);
    let W = 0;
    let H = 0;
    const fit = () => {
      const r = cv.getBoundingClientRect();
      W = r.width;
      H = r.height;
      cv.width = W * dpr;
      cv.height = H * dpr;
    };
    fit();
    const stopSize = observeSize(cv, fit);
    let sparks: Spark[] = [];
    let t0 = 0;
    let lastT = 0;
    let loop: ReturnType<typeof createLoop> | null = null;
    const dt = 1 / 60;
    const glows = glowSprites();
    const frame = (t: number) => {
      if (!t0) t0 = t;
      lastT = t;
      const s = (t - t0) / 1000;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, W, H);
      ctx.globalCompositeOperation = "lighter";
      let alive = 0;
      for (const q of sparks) {
        const k = s / q.life;
        if (k >= 1) continue;
        alive++;
        q.vx *= 0.985;
        q.vy = q.vy * 0.985 + 280 * dt;
        q.x += q.vx * dt;
        q.y += q.vy * dt;
        q.rot += q.vr * dt;
        drawSpark(ctx, glows, q, (1 - k) * (1 - k));
      }
      ctx.globalAlpha = 1;
      if (alive) return true;
      ctx.clearRect(0, 0, W, H);
      done.current?.();
      return false;
    };
    const start = setTimeout(() => {
      fit();
      sparks = makeSparks(n, W * ox, H * oy);
      loop = createLoop(cv, frame, () => {
        if (t0) t0 += performance.now() - lastT;
      });
    }, 60);
    return () => {
      clearTimeout(start);
      loop?.dispose();
      stopSize();
    };
  }, [n, ox, oy]);

  return <canvas ref={ref} aria-hidden="true" style={{ position: "absolute", inset: 0, width: "100%", height: "100%", pointerEvents: "none", zIndex: -1 }} />;
}

export function SparkBurst(props: SparkBurstProps) {
  const reduced = useReducedMotion();
  const tier = usePerfTier();
  const saving = usePowerSaving();
  return reduced || saving ? null : <BurstCanvas {...props} n={Math.max(1, Math.round((props.n ?? 170) * TIER_BURST[tier]))} />;
}
