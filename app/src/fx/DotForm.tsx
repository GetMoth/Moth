import { useEffect, useRef } from "react";
import { MKP } from "../brand/mark";
import { context2d, createLoop, observeSize } from "./loop";
import { IDLE_FRAME_MS, colourFor, idleLayer, igniteOne, launch, place, settleAt, sparkDue } from "./dotMotion";
import { baseAlpha, drawPoint, makeSprites, twinkle, type MarkPalette, type Point } from "./markSprites";
import { useMarkPalette } from "./glow";
import { canvasDpr, usePerfTier, usePowerSaving, type PerfTier } from "./perf";
import { useReducedMotion } from "./useReducedMotion";
import { t } from "../i18n/t";

export type DotFormProps = {
  text?: string;
  font?: string;
  lineHeight?: number;
  track?: number;
  gap?: number;
  across?: number;
  inset?: number;
  spec?: boolean;
  colors?: string[];
  dir?: "x" | "y";
  breaks?: number;
  /** How fast the moths fly in: 1 is the default, higher assembles sooner. */
  pace?: number;
  /** Dot size as a share of the grid spacing (0.34 by default). */
  dot?: number;
  label?: string;
};

const VW = 961;
const VH = 933;
const SOLID = 110;
const HOLE = 60;

type Mask = { w: number; h: number; main: Uint8ClampedArray; btn: Uint8ClampedArray | null };

function paintMark(g: CanvasRenderingContext2D, W: number, H: number, inset: number) {
  const sc = Math.min(W / VW, H / VH) * (1 - inset * 2);
  g.setTransform(sc, 0, 0, sc, (W - VW * sc) / 2, (H - VH * sc) / 2);
  g.fillStyle = "#fff";
  g.fill(new Path2D(MKP.head));
  g.fill(new Path2D(MKP.wings), "evenodd");
}

function paintButtons(g: CanvasRenderingContext2D, W: number, H: number, inset: number) {
  const sc = Math.min(W / VW, H / VH) * (1 - inset * 2);
  g.setTransform(sc, 0, 0, sc, (W - VW * sc) / 2, (H - VH * sc) / 2);
  g.fillStyle = "#fff";
  g.fill(new Path2D(MKP.btns));
}

function paintText(g: CanvasRenderingContext2D, W: number, H: number, p: DotFormProps) {
  const lines = String(p.text).split("\n");
  const font = p.font ?? "600 200px Unbounded";
  const m = /^(.*?)(\d+(?:\.\d+)?)px(.*)$/.exec(font);
  const face = (px: number) => (m ? `${m[1]}${px}px${m[3]}` : `${px}px sans-serif`);
  let size = m ? parseFloat(m[2]!) : 200;
  const lh = p.lineHeight ?? 0.92;
  g.font = face(size);
  const widest = Math.max(...lines.map((l) => g.measureText(l).width));
  size *= Math.min((W * 0.96) / (widest || 1), (H * 0.94) / (size * lh * lines.length), 1);
  g.font = face(size);
  if (p.track) g.letterSpacing = `${p.track * size}px`;
  g.fillStyle = "#fff";
  g.textAlign = "center";
  g.textBaseline = "middle";
  lines.forEach((l, i) => g.fillText(l, W / 2, H / 2 + (i - (lines.length - 1) / 2) * size * lh));
}

function rasterise(W: number, H: number, p: DotFormProps, inset: number): Mask | null {
  const make = (draw: (g: CanvasRenderingContext2D) => void) => {
    const c = document.createElement("canvas");
    c.width = Math.ceil(W);
    c.height = Math.ceil(H);
    const g = context2d(c);
    if (!g) return null;
    draw(g);
    return g.getImageData(0, 0, c.width, c.height).data;
  };
  const main = make((g) => (p.text ? paintText(g, W, H, p) : paintMark(g, W, H, inset)));
  if (!main) return null;
  const btn = p.spec && !p.text ? make((g) => paintButtons(g, W, H, inset)) : null;
  return { w: Math.ceil(W), h: Math.ceil(H), main, btn };
}

type Cell = { x: number; y: number; b: boolean };

function gridCells(mask: Mask, W: number, H: number, gap: number): Cell[] {
  const cells: Cell[] = [];
  const row = gap * 0.866;
  const alphaAt = (data: Uint8ClampedArray, x: number, y: number) => data[(Math.floor(y) * mask.w + Math.floor(x)) * 4 + 3] ?? 0;
  for (let y = gap / 2, r = 0; y < H; y += row, r++) {
    for (let x = r % 2 ? gap : gap / 2; x < W; x += gap) {
      if (alphaAt(mask.main, x, y) > SOLID) cells.push({ x, y, b: false });
      else if (mask.btn && alphaAt(mask.btn, x, y) > SOLID && alphaAt(mask.main, x, y) < HOLE) cells.push({ x, y, b: true });
    }
  }
  return cells;
}

function samplePoints(mask: Mask, W: number, H: number, p: DotFormProps, gap: number, rebuilt: boolean): Point[] {
  const cells = gridCells(mask, W, H, gap);
  if (!cells.length) return [];
  const along = p.dir === "x" ? "x" : "y";
  const lo = Math.min(...cells.map((c) => c[along]));
  const hi = Math.max(...cells.map((c) => c[along]));
  return cells.map((c) => {
    const q: Point = {
      hx: c.x + (c.b ? 0 : (Math.random() - 0.5) * gap * 0.16),
      hy: c.y + (c.b ? 0 : (Math.random() - 0.5) * gap * 0.16),
      sx: 0, sy: 0, del: 0, b: c.b, f: (c[along] - lo) / Math.max(1, hi - lo), ph: Math.random() * 9, bend: (Math.random() - 0.5) * W * 0.35, ex: 0, er: 0, ed: 1,
    };
    launch(q, W, H);
    if (rebuilt) q.del = -9;
    return q;
  });
}

type Surfaces = { cv: HTMLCanvasElement; host: HTMLElement; ctx: CanvasRenderingContext2D };

function surfacesFor(cv: HTMLCanvasElement | null): Surfaces | null {
  const host = cv?.parentElement;
  const ctx = cv ? context2d(cv) : null;
  if (!cv || !host || !ctx || typeof Path2D === "undefined") return null;
  return { cv, host, ctx };
}

function start({ cv, host, ctx }: Surfaces, p: DotFormProps, still: boolean, tier: PerfTier, pal: MarkPalette): () => void {
  const baseGap = p.gap ?? 4;
  const inset = p.inset ?? 0.08;
  const rate = p.breaks ?? 1.4;
  const pace = p.pace ?? 1;
  const dpr = canvasDpr(tier);
  const colour = colourFor(p, pal.colour);
  const spritesFor = (g: number) => makeSprites(g * (p.dot ?? 0.34), dpr, colour, pal.btn);
  let gap = baseGap;
  let sprites = spritesFor(gap);
  let idle = idleLayer(sprites, dpr);
  let W = 0;
  let H = 0;
  let pts: Point[] = [];
  let t0 = 0;
  let last = 0;
  let built = false;
  let settled = 0;

  const render = (s: number, dt: number) => {
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, W, H);
    ctx.globalCompositeOperation = "lighter";
    const settledNow = !still && s > settled;
    if (!settledNow && idle.baked()) idle.reset();
    if (settledNow && !idle.baked()) idle.bake(pts, W, s, H);
    const lit = sparkDue(still, s, pts.length, dt, rate) ? igniteOne(pts, s, Math.min(W, H)) : null;
    if (settledNow) {
      if (lit) idle.lift(lit, s);
      idle.frame(ctx, W, s, H);
      return;
    }
    const m = sprites.glowSize / 2;
    for (const q of pts) {
      const [x, y] = place(q, s, still);
      if (x < -m || y < -m || x > W + m || y > H + m) continue;
      drawPoint(ctx, sprites, q, x, y, baseAlpha(q) * twinkle(q, s), q.b || q.ex !== 0);
    }
    ctx.globalAlpha = 1;
  };

  const build = () => {
    const nw = host.offsetWidth;
    const nh = host.offsetHeight;
    if (nw < 2 || nh < 2 || (nw === W && nh === H && built)) return;
    W = nw;
    H = nh;
    cv.width = W * dpr;
    cv.height = H * dpr;
    const wide = p.across ? Math.max(baseGap, W / p.across) : baseGap;
    if (wide !== gap) {
      gap = wide;
      sprites = spritesFor(gap);
      idle = idleLayer(sprites, dpr);
    }
    const mask = rasterise(W, H, p, inset);
    pts = mask ? samplePoints(mask, W, H, p, gap, built) : [];
    settled = settleAt(pts);
    idle.reset();
    built = true;
    if (still) render(9, 0);
  };

  let dead = false;
  let stopSize: () => void = () => undefined;
  let loop: ReturnType<typeof createLoop> | null = null;
  let kick = 0;
  const go = () => {
    if (dead) return;
    build();
    stopSize = observeSize(host, build);
    if (still) return;
    loop = createLoop(
      cv,
      (t) => {
        if (!t0) t0 = t;
        const raw = (t - t0) / 1000;
        const s = raw * pace < settled ? raw * pace : settled + (raw - settled / pace);
        if ((s > settled || tier === "lite") && last && t - last < IDLE_FRAME_MS) return;
        const dt = last ? Math.min(0.05, (t - last) / 1000) : 0;
        last = t;
        render(s, dt);
      },
      () => {
        last = 0;
      },
    );
    cv.onclick = () => {
      t0 = 0;
      for (const q of pts) launch(q, W, H);
      settled = settleAt(pts);
      idle.reset();
    };
    kick = window.setTimeout(() => {
      if (!t0) render(9, 0);
    }, 350);
  };

  if (p.text && document.fonts?.load) document.fonts.load(p.font ?? "600 200px Unbounded").then(go, go);
  else go();

  return () => {
    dead = true;
    window.clearTimeout(kick);
    cv.onclick = null;
    loop?.dispose();
    stopSize();
  };
}

/**
 * Moths fly in along curved paths and assemble the Moth mark (or `text`) on a hex grid, filling top to bottom, then idle; now and then one breaks away, loops and returns. The canvas fills its parent, which must have a size. Clicking sends them out and back. Reduced motion and battery saving draw the assembled picture once; Lite effects draw 15 frames a second.
 */
export function DotForm({ label, ...props }: DotFormProps) {
  const name = label ?? t("Moth logo made of moths");
  const ref = useRef<HTMLCanvasElement>(null);
  const reduced = useReducedMotion();
  const tier = usePerfTier();
  const saving = usePowerSaving();
  const still = reduced || saving;
  const { text, font, lineHeight, track, gap, across, inset, spec, dir, breaks, pace, dot } = props;
  const colorKey = props.colors?.join(",");
  const pal = useMarkPalette();

  useEffect(() => {
    const surfaces = surfacesFor(ref.current);
    if (!surfaces) return undefined;
    const colors = colorKey ? colorKey.split(",") : undefined;
    return start(surfaces, { text, font, lineHeight, track, gap, across, inset, spec, colors, dir, breaks, pace, dot }, still, tier, pal);
  }, [text, font, lineHeight, track, gap, across, inset, spec, colorKey, dir, breaks, pace, dot, still, tier, pal]);

  return <canvas ref={ref} data-fx="dotform" role="img" aria-label={name} style={{ position: "absolute", inset: 0, width: "100%", height: "100%", display: "block", cursor: still ? undefined : "pointer" }} />;
}
