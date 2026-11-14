import { TAU, context2d } from "./loop";

export type Point = {
  hx: number; hy: number; sx: number; sy: number; del: number; b: boolean; f: number; ph: number; bend: number; ex: number; er: number; ed: number;
};

export const colourAt = (f: number): [number, number, number] =>
  f < 0.5
    ? [255, Math.round(208 - 58 * f), Math.round(140 - 138 * f)]
    : [Math.round(255 - 62 * (f - 0.5)), Math.round(179 - 166 * (f - 0.5)), Math.round(71 - 58 * (f - 0.5))];

export type Rgb = readonly [number, number, number];

/** A mark colour ramp from stops, head (0) to base (1). */
export const rampOf = (stops: ReadonlyArray<readonly [number, Rgb]>) => (f: number): [number, number, number] => {
  let i = 0;
  while (i < stops.length - 2 && f > stops[i + 1]![0]) i++;
  const [f0, a] = stops[i]!;
  const [f1, b] = stops[i + 1]!;
  const k = Math.min(1, Math.max(0, (f - f0) / (f1 - f0)));
  return [0, 1, 2].map((j) => Math.round(a[j]! + (b[j]! - a[j]!) * k)) as [number, number, number];
};

export type MarkPalette = { colour: (f: number) => readonly number[]; btn: readonly number[] };

const BUCKETS = 24;
const bucketOf = (f: number) => Math.min(BUCKETS - 1, Math.floor(f * BUCKETS));

export type Sprites = { dot: HTMLCanvasElement[]; glow: HTMLCanvasElement[]; btn: HTMLCanvasElement; btnGlow: HTMLCanvasElement; dotSize: number; glowSize: number; btnSize: number; dpr: number };

function sprite(size: number, dpr: number, paint: (g: CanvasRenderingContext2D, px: number, r: number) => void): HTMLCanvasElement {
  const c = document.createElement("canvas");
  const px = Math.max(1, Math.ceil(size * dpr));
  c.width = px;
  c.height = px;
  const g = context2d(c);
  if (g) paint(g, px, (size * dpr) / 2);
  return c;
}

const disc = (rgb: readonly number[]) => (g: CanvasRenderingContext2D, px: number, r: number) => {
  g.fillStyle = `rgb(${rgb})`;
  g.beginPath();
  g.arc(px / 2, px / 2, r, 0, TAU);
  g.fill();
};

const halo = (rgb: readonly number[]) => (g: CanvasRenderingContext2D, px: number, r: number) => {
  const gr = g.createRadialGradient(px / 2, px / 2, 0, px / 2, px / 2, r);
  gr.addColorStop(0, `rgba(${rgb},0.45)`);
  gr.addColorStop(1, `rgba(${rgb},0)`);
  g.fillStyle = gr;
  g.fillRect(0, 0, px, px);
};

const BTN: readonly number[] = [255, 241, 214];
export const NIGHT_MARK: MarkPalette = { colour: colourAt, btn: BTN };

/** Pre-rendered dots and glows, so a frame is `drawImage` plus `globalAlpha` with no path, gradient or colour string per point. */
export function makeSprites(R: number, dpr: number, colour: (f: number) => readonly number[] = colourAt, btnRgb: readonly number[] = BTN): Sprites {
  const centre = (i: number) => colour((i + 0.5) / BUCKETS);
  const dotSize = R * 2;
  const btnSize = R * 2.3;
  const glowSize = R * 8;
  const drawn = (size: number) => Math.max(1, Math.ceil(size * dpr)) / dpr;
  return {
    dot: Array.from({ length: BUCKETS }, (_, i) => sprite(dotSize, dpr, disc(centre(i)))),
    glow: Array.from({ length: BUCKETS }, (_, i) => sprite(glowSize, dpr, halo(centre(i)))),
    btn: sprite(btnSize, dpr, disc(btnRgb)),
    btnGlow: sprite(glowSize, dpr, halo(btnRgb)),
    dotSize: drawn(dotSize),
    glowSize: drawn(glowSize),
    btnSize: drawn(btnSize),
    dpr,
  };
}

export const baseAlpha = (q: Point) => (q.b ? 1 : 0.92 - q.f * 0.22);
export const twinkle = (q: Point, s: number) => 0.8 + 0.2 * Math.sin(s * 2.2 + q.ph * 3);

/** One point: its glow (buttons and ignited moths) and dot, as sprites at `al` opacity. */
export function drawPoint(ctx: CanvasRenderingContext2D, sp: Sprites, q: Point, x: number, y: number, al: number, glow: boolean) {
  const bi = bucketOf(q.f);
  ctx.globalAlpha = al;
  if (glow) {
    const h = sp.glowSize / 2;
    ctx.drawImage(q.b ? sp.btnGlow : sp.glow[bi]!, x - h, y - h, sp.glowSize, sp.glowSize);
  }
  const size = q.b ? sp.btnSize : sp.dotSize;
  const snap = (v: number) => Math.round((v - size / 2) * sp.dpr) / sp.dpr;
  ctx.drawImage(q.b ? sp.btn : sp.dot[bi]!, snap(x), snap(y), size, size);
}
