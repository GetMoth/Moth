import { useEffect, useRef } from "react";
import { TAU, context2d, createLoop, observeSize, type Loop } from "./loop";
import { TIER_POINTS, usePerfTier } from "./perf";
import { spawn, steer, type Moth } from "./flight";
import type { MothSwarmProps } from "./MothSwarm";

export type FlierKind = "leaves";

type Trail = { x: number; y: number; life: number; r: number; c: string };
type Flier = Moth & { trail: Trail[]; spin: number; hue: number; flip: number };

const LEAF = [["#f3a14e", "#b8461c"], ["#f6c46a", "#c47a20"], ["#e8763a", "#8f3412"], ["#d98a3d", "#7a2f0e"]];

function maple(ctx: CanvasRenderingContext2D, s: number) {
  const p = [[0, -1], [0.16, -0.58], [0.5, -0.74], [0.4, -0.32], [0.88, -0.18], [0.5, 0.04], [0.6, 0.4], [0.16, 0.24], [0.04, 0.56], [-0.04, 0.56], [-0.16, 0.24], [-0.6, 0.4], [-0.5, 0.04], [-0.88, -0.18], [-0.4, -0.32], [-0.5, -0.74], [-0.16, -0.58]];
  ctx.beginPath();
  p.forEach(([x, y], i) => (i ? ctx.lineTo(x! * s, y! * s) : ctx.moveTo(x! * s, y! * s)));
  ctx.closePath();
}

function sparkle(ctx: CanvasRenderingContext2D, x: number, y: number, r: number) {
  ctx.beginPath();
  ctx.moveTo(x, y - r);
  ctx.quadraticCurveTo(x, y, x + r, y);
  ctx.quadraticCurveTo(x, y, x, y + r);
  ctx.quadraticCurveTo(x, y, x - r, y);
  ctx.quadraticCurveTo(x, y, x, y - r);
  ctx.fill();
}

/** A swarm round the card in the moths' flight (same steering), with a theme's flier: leaves that flip and catch the light. */
export function FlierCanvas({ n = 9, size = 1.6, pad = 44, behind = false, kind }: MothSwarmProps & { kind: FlierKind }) {
  const tier = usePerfTier();
  const ref = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const cv = ref.current;
    const host = cv?.parentElement;
    const ctx = cv ? context2d(cv) : null;
    if (!cv || !host || !ctx) return;
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    let W = 0;
    let H = 0;
    let last = performance.now();
    let loop: Loop | null = null;
    const fit = () => {
      const w = host.offsetWidth;
      const h = host.offsetHeight;
      if (w === W && h === H) return;
      W = w;
      H = h;
      cv.width = (W + 2 * pad) * dpr;
      cv.height = (H + 2 * pad) * dpr;
      loop?.restart();
    };
    fit();
    const stopSize = observeSize(host, fit);
    const count = Math.max(3, Math.ceil(n * 1.4 * TIER_POINTS[tier]));
    const fliers: Flier[] = Array.from({ length: count }, (_, i) => ({ ...spawn(pad, W, H), trail: [], spin: Math.random() * TAU, hue: i, flip: Math.random() * TAU }));
    const R = size * 7;
    loop = createLoop(
      cv,
      (t) => {
        const dt = Math.min(0.05, (t - last) / 1000);
        last = t;
        const s = t / 1000;
        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        ctx.clearRect(0, 0, W + 2 * pad, H + 2 * pad);

        for (const f of fliers) {
          steer(f, pad, W, H, dt, s);
          f.spin += dt * 2.5;
          f.flip += dt * 5;
          if (Math.random() < dt * 10) f.trail.push({ x: f.x + (Math.random() - 0.5) * 4, y: f.y + (Math.random() - 0.5) * 4, life: 0, r: Math.random() * 1.5 + 0.8, c: "#ffcf7a" });
          for (let i = f.trail.length - 1; i >= 0; i--) {
            const q = f.trail[i]!;
            q.life += dt;
            if (q.life > 0.9) { f.trail.splice(i, 1); continue; }
            const a = 1 - q.life / 0.9;
            ctx.globalAlpha = a;
            ctx.fillStyle = q.c;
            ctx.shadowColor = "#f08a2c";
            ctx.shadowBlur = 6;
            sparkle(ctx, q.x, q.y + q.life * 12, q.r * (1 + a));
          }
          ctx.globalAlpha = 1;
          ctx.shadowBlur = 0;
          {
            const [hi, lo] = LEAF[f.hue % LEAF.length]!;
            const face = Math.cos(f.flip);
            ctx.save();
            ctx.translate(f.x, f.y);
            ctx.rotate(f.th + Math.PI / 2 + Math.sin(f.spin) * 0.5);
            ctx.scale(Math.max(0.15, Math.abs(face)), 1);
            ctx.shadowColor = "rgba(120,50,10,0.45)";
            ctx.shadowBlur = 6;
            ctx.shadowOffsetY = 3;
            const g = ctx.createLinearGradient(-R, -R, R, R);
            g.addColorStop(0, face > 0 ? hi! : lo!);
            g.addColorStop(1, face > 0 ? lo! : hi!);
            ctx.fillStyle = g;
            maple(ctx, R);
            ctx.fill();
            ctx.shadowBlur = 0;
            ctx.shadowOffsetY = 0;
            ctx.strokeStyle = "rgba(80,30,6,0.5)";
            ctx.lineWidth = 0.8;
            ctx.beginPath();
            ctx.moveTo(0, -R * 0.85);
            ctx.lineTo(0, R * 0.95);
            ctx.stroke();
            if (face > 0.85) {
              ctx.fillStyle = `rgba(255,236,190,${((face - 0.85) * 5).toFixed(3)})`;
              maple(ctx, R * 0.9);
              ctx.fill();
            }
            ctx.restore();
          }
        }
        if (tier === "lite") return false;
      },
      () => {
        last = performance.now();
      },
    );
    return () => {
      loop?.dispose();
      stopSize();
    };
  }, [n, size, pad, kind, tier]);

  return <canvas ref={ref} aria-hidden="true" data-fx={kind} style={{ position: "absolute", left: -pad, top: -pad, width: `calc(100% + ${2 * pad}px)`, height: `calc(100% + ${2 * pad}px)`, pointerEvents: "none", zIndex: behind ? -1 : 0 }} />;
}
