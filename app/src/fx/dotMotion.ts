import { TAU, context2d } from "./loop";
import { baseAlpha, colourAt, drawPoint, twinkle, type Point, type Sprites } from "./markSprites";

export const IDLE_FRAME_MS = 66;
const STATIC_TWINKLE = 0.9;
const TWINKLERS = 6;
const CREAM: readonly number[] = [255, 241, 214];

const hex = (s: string): number[] => [1, 3, 5].map((i) => parseInt(s.slice(i, i + 2), 16));

function lerp(stops: number[][], f: number): number[] {
  if (stops.length === 1) return stops[0]!;
  const at = Math.min(1, Math.max(0, f)) * (stops.length - 1);
  const i = Math.min(stops.length - 2, Math.floor(at));
  const k = at - i;
  const a = stops[i]!;
  const b = stops[i + 1]!;
  return [0, 1, 2].map((j) => Math.round(a[j]! + (b[j]! - a[j]!) * k));
}

export function colourFor(props: { spec?: boolean; colors?: string[]; text?: string }, spec: (f: number) => readonly number[] = colourAt): (f: number) => readonly number[] {
  if (props.colors?.length) {
    const stops = props.colors.map(hex);
    return (f) => lerp(stops, f);
  }
  return props.spec && !props.text ? spec : () => CREAM;
}

export function launch(q: Point, W: number, H: number = W) {
  const a = Math.random() * TAU;
  const d = Math.max(W, H) * (0.5 + Math.random() * 0.45);
  q.sx = W / 2 + Math.cos(a) * d;
  q.sy = H / 2 + Math.sin(a) * d;
  q.del = Math.random() * 0.8 + q.f * 0.5;
  q.ex = 0;
}

export function place(q: Point, s: number, still: boolean): [number, number] {
  const u = still ? 1 : Math.min(1, Math.max(0, (s - q.del) / 1.4));
  let x: number;
  let y: number;
  if (u < 1) {
    const e = 1 - Math.pow(1 - u, 3);
    const bb = Math.sin(Math.PI * e) * q.bend;
    x = q.sx + (q.hx - q.sx) * e + bb * 0.5;
    y = q.sy + (q.hy - q.sy) * e - bb * 0.5;
  } else {
    x = q.hx + Math.sin(s * 1.3 + q.ph) * 0.45;
    y = q.hy + Math.cos(s * 1.1 + q.ph * 1.3) * 0.45;
  }
  if (q.ex) {
    const v = (s - q.ex) / 2.4;
    if (v >= 1) q.ex = 0;
    else {
      const w = v * TAU;
      x += q.er * Math.sin(w) * q.ed;
      y += q.er * 0.7 * (Math.cos(w) - 1);
    }
  }
  return [x, y];
}

/** When every point has arrived; after that the picture only twinkles, so frames drop to 15 fps. */
export const settleAt = (pts: Point[]) => pts.reduce((m, q) => Math.max(m, q.del), 0) + 1.4;

export function sparkDue(still: boolean, s: number, count: number, dt: number, rate = 1.4): boolean {
  if (still || s <= 2.6 || count === 0) return false;
  return Math.random() < rate * dt;
}

export function igniteOne(pts: Point[], s: number, W: number): Point | null {
  const q = pts[Math.floor(Math.random() * pts.length)]!;
  if (q.ex || q.b) return null;
  q.ex = s;
  q.er = W * (0.06 + Math.random() * 0.12);
  q.ed = Math.random() < 0.5 ? 1 : -1;
  return q;
}

/**
 * Once every point has arrived the picture is baked into a bitmap (dots at their mean twinkle). Each frame then blits it
 * and redraws only what moves: ignited moths (erased from the bitmap while away) and a sixth of the dots, twinkling.
 */
export function idleLayer(sp: Sprites, dpr: number) {
  let bitmap: HTMLCanvasElement | null = null;
  let bctx: CanvasRenderingContext2D | null = null;
  let twinklers: Point[] = [];
  const movers = new Set<Point>();
  const home = (q: Point, s: number) => ({ x: q.hx + Math.sin(s * 1.3 + q.ph) * 0.45, y: q.hy + Math.cos(s * 1.1 + q.ph * 1.3) * 0.45 });

  return {
    baked: () => bitmap !== null,
    reset: () => {
      bitmap = null;
      bctx = null;
      twinklers = [];
      movers.clear();
    },
    bake(pts: Point[], W: number, s: number, H: number = W) {
      bitmap = document.createElement("canvas");
      bitmap.width = Math.ceil(W * dpr);
      bitmap.height = Math.ceil(H * dpr);
      bctx = context2d(bitmap);
      twinklers = pts.filter((q, i) => !q.b && i % TWINKLERS === 0);
      movers.clear();
      if (!bctx) return;
      bctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      bctx.globalCompositeOperation = "lighter";
      for (const q of pts) {
        if (q.ex) {
          movers.add(q);
          continue;
        }
        const p = home(q, s);
        drawPoint(bctx, sp, q, p.x, p.y, baseAlpha(q) * STATIC_TWINKLE, q.b);
      }
      bctx.globalAlpha = 1;
    },
    lift(q: Point, s: number) {
      if (!bctx) return;
      const p = home(q, s);
      bctx.globalCompositeOperation = "destination-out";
      drawPoint(bctx, sp, q, p.x, p.y, 1, false);
      bctx.globalCompositeOperation = "lighter";
      bctx.globalAlpha = 1;
      movers.add(q);
    },
    frame(ctx: CanvasRenderingContext2D, W: number, s: number, H: number = W) {
      if (bitmap) ctx.drawImage(bitmap, 0, 0, W, H);
      for (const q of twinklers) {
        const extra = twinkle(q, s) - STATIC_TWINKLE;
        if (extra <= 0) continue;
        const p = home(q, s);
        drawPoint(ctx, sp, q, p.x, p.y, baseAlpha(q) * extra, false);
      }
      for (const q of movers) {
        const [x, y] = place(q, s, false);
        if (!q.ex) {
          movers.delete(q);
          if (bctx) drawPoint(bctx, sp, q, q.hx, q.hy, baseAlpha(q) * STATIC_TWINKLE, false);
          continue;
        }
        drawPoint(ctx, sp, q, x, y, baseAlpha(q) * twinkle(q, s), true);
      }
      ctx.globalAlpha = 1;
    },
  };
}

