import { useEffect, useRef } from "react";
import { TAU, context2d, createLoop, observeSize, type Loop } from "./loop";
import { hostShape, layer, rnd, roundRect, type Layer } from "./cardFx";
import { TIER_POINTS, usePerfTier } from "./perf";
import type { MothSwarmProps } from "./MothSwarm";

type Rgb = readonly [number, number, number];
type Bulb = { x: number; y: number; nx: number; ny: number; c: number; a: number; wx: number; wy: number; rx: number; ry: number; rim: boolean };
type Frame = [number, number, number, number];
type Sprites = { on: HTMLCanvasElement; dim: HTMLCanvasElement; w: number; h: number };
type Spr = { c: HTMLCanvasElement; wu: number; hu: number };
type Ornament = Spr & { cy: number; rb: number };
type Bauble = { x: number; y: number; a0: number; v: number; sc: number; ph: number; th: number };
type RibPoint = { x: number; y: number; ox: number; oy: number };
type Rib = { p: RibPoint[]; closed: boolean };
type Swag = { pts: { x: number; y: number; nx: number; ny: number; s: number }[] };

const COLOURS: readonly Rgb[] = [
  [232, 44, 58],
  [255, 184, 40],
  [46, 184, 92],
  [52, 120, 236],
  [255, 232, 190],
];
const GREENS: readonly Rgb[] = [
  [11, 42, 24],
  [16, 58, 34],
  [21, 74, 42],
  [28, 90, 51],
  [14, 51, 32],
  [35, 107, 59],
];
const KINDS = ["gold", "red", "silver", "red", "gold", "silver", "red", "gold"] as const;
const STOPS: Record<(typeof KINDS)[number], readonly [number, string][]> = {
  gold: [[0, "#fff3bd"], [0.35, "#f0c24a"], [0.75, "#b8820f"], [1, "#6d4707"]],
  red: [[0, "#ff9b94"], [0.35, "#e0303b"], [0.75, "#9c1424"], [1, "#52070f"]],
  silver: [[0, "#ffffff"], [0.35, "#d5dce4"], [0.75, "#8f9aa8"], [1, "#4a525e"]],
};
const MODES = 5;
const SS = 4;
const GLOW_R = 36;
const css = (c: Rgb, a: number) => `rgba(${Math.round(c[0])},${Math.round(c[1])},${Math.round(c[2])},${a})`;
const shade = (c: Rgb, f: number): Rgb => [c[0] * f, c[1] * f, c[2] * f];
const mix = (c: Rgb, f: number): Rgb => [c[0] + (255 - c[0]) * f, c[1] + (255 - c[1]) * f, c[2] + (255 - c[2]) * f];
const smooth = (a: number, b: number, x: number) => {
  const t = Math.min(1, Math.max(0, (x - a) / (b - a)));
  return t * t * (3 - 2 * t);
};
const hash = (i: number) => {
  const x = Math.sin(i * 127.1 + 311.7) * 43758.5453;
  return x - Math.floor(x);
};

function canvasOf(w: number, h: number) {
  const cv = document.createElement("canvas");
  cv.width = Math.max(1, Math.ceil(w));
  cv.height = Math.max(1, Math.ceil(h));
  return cv;
}

function glowSprite(c: Rgb): HTMLCanvasElement {
  const S = 64;
  const cv = canvasOf(S, S);
  const g = cv.getContext("2d")!;
  const grad = g.createRadialGradient(S / 2, S / 2, 0, S / 2, S / 2, S / 2);
  grad.addColorStop(0, css(c, 1));
  grad.addColorStop(0.28, css(c, 0.55));
  grad.addColorStop(0.62, css(c, 0.14));
  grad.addColorStop(1, css(c, 0));
  g.fillStyle = grad;
  g.fillRect(0, 0, S, S);
  return cv;
}

function sparkleSprite(): HTMLCanvasElement {
  const S = 64;
  const cv = canvasOf(S, S);
  const g = cv.getContext("2d")!;
  const c = S / 2;
  const grad = g.createRadialGradient(c, c, 0, c, c, c * 0.35);
  grad.addColorStop(0, "rgba(255,255,255,1)");
  grad.addColorStop(1, "rgba(255,244,214,0)");
  g.fillStyle = grad;
  g.fillRect(0, 0, S, S);
  g.fillStyle = "rgba(255,250,236,0.95)";
  for (const r of [0, Math.PI / 2]) {
    g.save();
    g.translate(c, c);
    g.rotate(r);
    g.beginPath();
    g.moveTo(-c, 0);
    g.lineTo(0, -2.2);
    g.lineTo(c, 0);
    g.lineTo(0, 2.2);
    g.closePath();
    g.fill();
    g.restore();
  }
  return cv;
}

function glassPath(g: CanvasRenderingContext2D, wd: number, len: number, sw: number) {
  g.beginPath();
  g.moveTo(-sw / 2, 0);
  g.bezierCurveTo(-sw * 0.85, len * 0.3, -wd * 0.56, len * 1.02, 0, len);
  g.bezierCurveTo(wd * 0.56, len * 1.02, sw * 0.85, len * 0.3, sw / 2, 0);
  g.closePath();
}

/** A glass bulb of colour c drawn once, lit and unlit, at SS times its size; the glass starts at y 0 and points along +y. */
function bulbSprites(c: Rgb, wd: number, len: number, sw: number): Sprites {
  const w = wd * 1.5;
  const h = len + 1;
  const make = (lit: boolean) => {
    const cv = canvasOf(w * SS, h * SS);
    const g = cv.getContext("2d")!;
    g.setTransform(SS, 0, 0, SS, (w * SS) / 2, SS * 0.3);
    glassPath(g, wd, len, sw);
    const grad = g.createRadialGradient(0, len * 0.42, 0, 0, len * 0.42, len * 0.78);
    if (lit) {
      grad.addColorStop(0, css(mix(c, 0.82), 1));
      grad.addColorStop(0.3, css(mix(c, 0.18), 1));
      grad.addColorStop(0.7, css(c, 1));
      grad.addColorStop(1, css(shade(c, 0.6), 1));
    } else {
      grad.addColorStop(0, css(shade(c, 0.62), 1));
      grad.addColorStop(1, css(shade(c, 0.3), 1));
    }
    g.fillStyle = grad;
    g.fill();
    g.lineWidth = 0.7;
    g.strokeStyle = css(shade(c, lit ? 0.4 : 0.18), 0.9);
    g.stroke();
    if (lit) {
      g.fillStyle = "rgba(255,255,244,0.4)";
      g.beginPath();
      g.ellipse(0, len * 0.42, wd * 0.2, len * 0.3, 0, 0, TAU);
      g.fill();
      g.fillStyle = "rgba(255,255,248,0.95)";
      g.beginPath();
      g.ellipse(0, len * 0.4, wd * 0.09, len * 0.2, 0, 0, TAU);
      g.fill();
    }
    g.fillStyle = `rgba(255,255,255,${lit ? 0.9 : 0.45})`;
    g.beginPath();
    g.ellipse(-wd * 0.22, len * 0.3, wd * 0.07, len * 0.12, 0.15, 0, TAU);
    g.fill();
    return cv;
  };
  return { on: make(true), dim: make(false), w, h };
}

/** A pine sprig pointing along +x, drawn once: a curved stem with paired tapered needles, optionally with pale tips; one unit is pu pixels. */
function sprigSprite(col: Rgb, tip: Rgb | null, pu: number, seed: number): Spr {
  const L = 10;
  const NL = 4.6;
  const wu = L + NL * 0.7 + 1;
  const hu = NL * 2 + 2;
  const cv = canvasOf(wu * pu, hu * pu);
  const g = cv.getContext("2d")!;
  g.setTransform(pu, 0, 0, pu, 0.5 * pu, (hu / 2) * pu);
  const bend = seed % 2 ? 0.9 : -0.9;
  g.strokeStyle = css(shade(col, 0.8), 1);
  g.lineWidth = 0.55;
  g.lineCap = "round";
  g.beginPath();
  g.moveTo(0, 0);
  g.quadraticCurveTo(L * 0.5, bend * 0.5, L, bend * 0.2);
  g.stroke();
  const n = 8;
  const needle = (x: number, y: number, ang: number, len: number, shadeF: number, light: boolean) => {
    const tx = x + Math.cos(ang) * len;
    const ty = y + Math.sin(ang) * len;
    g.fillStyle = css(light && tip ? tip : shade(col, shadeF), light && tip ? 0.85 : 1);
    const k = light && tip ? 0.55 : 0;
    const bx = x + (tx - x) * k;
    const by = y + (ty - y) * k;
    g.beginPath();
    g.moveTo(bx - 0.3 * Math.sin(ang), by + 0.3 * Math.cos(ang));
    g.lineTo(tx, ty);
    g.lineTo(bx + 0.5 * Math.sin(ang), by - 0.5 * Math.cos(ang));
    g.closePath();
    g.fill();
  };
  for (let i = 0; i < n; i++) {
    const t = (i + 0.5) / n;
    const x = L * t;
    const y = bend * (0.5 * 2 * t * (1 - t) + 0.2 * t * t);
    for (const sg of [1, -1]) {
      const len = NL * (1 - 0.55 * t) * (0.85 + 0.3 * hash(i * 2 + seed + (sg > 0 ? 0 : 50)));
      const ang = sg * (0.78 - 0.3 * t + 0.1 * hash(i + seed));
      needle(x, y, ang, len, 0.85 + 0.3 * hash(i * 3 + seed), false);
      if (tip) needle(x, y, ang, len, 1, true);
    }
  }
  needle(L, bend * 0.2, 0, NL * 0.7, 1, false);
  if (tip) needle(L, bend * 0.2, 0, NL * 0.7, 1, true);
  return { c: cv, wu, hu };
}

function ornamentSprite(kind: (typeof KINDS)[number], pu: number): Ornament {
  const rb = 5.2;
  const capTop = 0.9;
  const cy = capTop + 2 + rb - 0.5;
  const wu = 2 * rb + 2;
  const hu = cy + rb + 1;
  const cv = canvasOf(wu * pu, hu * pu);
  const g = cv.getContext("2d")!;
  g.setTransform(pu, 0, 0, pu, (wu / 2) * pu, 0);
  const grad = g.createRadialGradient(-rb * 0.35, cy - rb * 0.4, rb * 0.1, 0, cy, rb * 1.05);
  for (const [o, c] of STOPS[kind]) grad.addColorStop(o, c);
  g.fillStyle = grad;
  g.beginPath();
  g.arc(0, cy, rb, 0, TAU);
  g.fill();
  g.lineWidth = 0.35;
  g.strokeStyle = "rgba(0,0,0,0.35)";
  g.stroke();
  g.save();
  g.beginPath();
  g.arc(0, cy, rb, 0, TAU);
  g.clip();
  g.fillStyle = "rgba(255,255,255,0.14)";
  g.translate(0, cy);
  g.rotate(-0.5);
  g.fillRect(-rb, -0.5, 2 * rb, 1.3);
  g.restore();
  g.strokeStyle = "rgba(255,255,255,0.22)";
  g.lineWidth = 0.4;
  g.beginPath();
  g.arc(0, cy, rb * 0.86, 0.2, 1.2);
  g.stroke();
  g.fillStyle = "rgba(255,255,255,0.92)";
  g.beginPath();
  g.ellipse(-rb * 0.38, cy - rb * 0.4, rb * 0.26, rb * 0.15, -0.7, 0, TAU);
  g.fill();
  g.fillStyle = "rgba(235,246,255,0.5)";
  g.beginPath();
  g.ellipse(rb * 0.42, cy + rb * 0.42, rb * 0.11, rb * 0.07, 0.7, 0, TAU);
  g.fill();
  const cap = g.createLinearGradient(-1.4, 0, 1.4, 0);
  cap.addColorStop(0, "#9a7020");
  cap.addColorStop(0.4, "#f6dc82");
  cap.addColorStop(1, "#8a6218");
  g.fillStyle = cap;
  g.fillRect(-1.4, capTop, 2.8, 2);
  g.strokeStyle = "#caa24a";
  g.lineWidth = 0.4;
  g.beginPath();
  g.arc(0, 0.8, 0.7, 0, TAU);
  g.stroke();
  return { c: cv, wu, hu, cy, rb };
}

function hollySprite(pu: number): Spr {
  const wu = 26;
  const hu = 26;
  const cv = canvasOf(wu * pu, hu * pu);
  const g = cv.getContext("2d")!;
  g.setTransform(pu, 0, 0, pu, (wu / 2) * pu, (hu / 2) * pu);
  const L = 11;
  const w = 5;
  const xs = [0.12, 0.38, 0.62];
  const upper: [number, number][] = [];
  xs.forEach((x, i) => {
    upper.push([L * (x + 0.05), w * 0.28]);
    upper.push([L * (x + 0.16), w * 0.52 * (1 - 0.18 * i)]);
  });
  const leaf = (ang: number) => {
    g.save();
    g.rotate(ang);
    g.beginPath();
    g.moveTo(0, 0);
    for (const [x, y] of upper) g.lineTo(x, y);
    g.lineTo(L, 0);
    for (let i = upper.length - 1; i >= 0; i--) g.lineTo(upper[i]![0], -upper[i]![1]);
    g.closePath();
    const gr = g.createLinearGradient(0, -w / 2, 0, w / 2);
    gr.addColorStop(0, "#2e7a45");
    gr.addColorStop(1, "#124a28");
    g.fillStyle = gr;
    g.fill();
    g.lineWidth = 0.35;
    g.strokeStyle = "rgba(5,30,15,0.8)";
    g.stroke();
    g.strokeStyle = "rgba(170,225,170,0.6)";
    g.lineWidth = 0.35;
    g.beginPath();
    g.moveTo(0, 0);
    g.lineTo(L * 0.92, 0);
    g.stroke();
    g.restore();
  };
  leaf(-0.62);
  leaf(0.62);
  for (const [x, y] of [
    [0.9, -1.3],
    [-0.8, 0.5],
    [1.6, 1.1],
  ] as const) {
    const gr = g.createRadialGradient(x - 0.4, y - 0.4, 0.1, x, y, 1.7);
    gr.addColorStop(0, "#ff8a84");
    gr.addColorStop(0.5, "#d3202b");
    gr.addColorStop(1, "#7f0f19");
    g.fillStyle = gr;
    g.beginPath();
    g.arc(x, y, 1.7, 0, TAU);
    g.fill();
    g.fillStyle = "rgba(255,255,255,0.85)";
    g.beginPath();
    g.arc(x - 0.5, y - 0.55, 0.38, 0, TAU);
    g.fill();
  }
  return { c: cv, wu, hu };
}

function rrPath(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  g.moveTo(x + r, y);
  g.arcTo(x + w, y, x + w, y + h, r);
  g.arcTo(x + w, y + h, x, y + h, r);
  g.arcTo(x, y + h, x, y, r);
  g.arcTo(x, y, x + w, y, r);
  g.closePath();
}

/** A point at distance u round a rounded rectangle (clockwise from the top left), with the inward normal. */
function rimOf(x0: number, y0: number, w: number, h: number, r: number) {
  const P = 2 * (w + h) - 8 * r + 2 * Math.PI * r;
  const arc = (Math.PI * r) / 2;
  const parts: { len: number; at: (t: number) => Frame }[] = [
    { len: w - 2 * r, at: (t) => [x0 + r + t * (w - 2 * r), y0, 0, 1] },
    { len: arc, at: (t) => corner(x0 + w - r, y0 + r, -Math.PI / 2 + t * (Math.PI / 2)) },
    { len: h - 2 * r, at: (t) => [x0 + w, y0 + r + t * (h - 2 * r), -1, 0] },
    { len: arc, at: (t) => corner(x0 + w - r, y0 + h - r, t * (Math.PI / 2)) },
    { len: w - 2 * r, at: (t) => [x0 + w - r - t * (w - 2 * r), y0 + h, 0, -1] },
    { len: arc, at: (t) => corner(x0 + r, y0 + h - r, Math.PI / 2 + t * (Math.PI / 2)) },
    { len: h - 2 * r, at: (t) => [x0, y0 + h - r - t * (h - 2 * r), 1, 0] },
    { len: arc, at: (t) => corner(x0 + r, y0 + r, Math.PI + t * (Math.PI / 2)) },
  ];
  const corner = (cx: number, cy: number, a: number): Frame => [cx + Math.cos(a) * r, cy + Math.sin(a) * r, -Math.cos(a), -Math.sin(a)];
  const at = (u: number): Frame => {
    let p = ((u % P) + P) % P;
    for (const part of parts) {
      if (p <= part.len) return part.at(part.len > 0 ? p / part.len : 0);
      p -= part.len;
    }
    return parts[0]!.at(0);
  };
  return { P, at };
}

const modeLevel = (m: number, i: number, s: number) => {
  switch (m) {
    case 0:
      return 0.2 + 0.8 * smooth(0.25, 0.7, 0.5 + 0.5 * Math.sin(TAU * (s / 7 - i / 11)));
    case 1:
      return 0.2 + 0.8 * smooth(-0.3, 0.3, Math.sin((TAU * s) / 2.6 + (i % 2) * Math.PI));
    case 2: {
      const v = 0.5 + 0.5 * Math.sin(TAU * (0.28 + 0.5 * hash(i)) * s + hash(i + 9) * TAU);
      return 0.22 + 0.78 * v * v;
    }
    case 3:
      return 0.3 + 0.7 * (0.5 + 0.5 * Math.sin((TAU * s) / 4.5 + i * 0.05));
    default:
      return 0.5;
  }
};

const glintOf = (i: number, s: number, white: boolean) => {
  const v = Math.max(0, Math.sin(TAU * (0.2 + 0.22 * hash(i + 3)) * s + hash(i + 17) * TAU));
  return (white ? 1 : 0.4) * v ** 16;
};

/** Christmas's effect: C7 bulbs on a twisted wire woven through a snow-dusted pine garland round the cover (or swagged along the top and sides of the Rewind screen), with swaying glass baubles, holly and a star, the lights cycling through chase, flash, twinkle, breathe and sparkle patterns and spilling colour onto the needles; anywhere else a few soft bulb glows behind the content. */
export function LightsCanvas({ pad = 44, size = 1.6, over = false, behind = false, pulse = 0 }: MothSwarmProps) {
  const tier = usePerfTier();
  const ref = useRef<HTMLCanvasElement>(null);
  const pulseRef = useRef(pulse);
  useEffect(() => {
    pulseRef.current = pulse;
  }, [pulse]);

  useEffect(() => {
    const cv = ref.current;
    const host = cv?.parentElement;
    const ctx = cv ? context2d(cv) : null;
    if (!cv || !host || !ctx) return;
    const screenDpr = Math.min(2, window.devicePixelRatio || 1);
    const density = Math.max(0.45, TIER_POINTS[tier]) * (size / 1.6);
    const halos = COLOURS.map(glowSprite);
    const sparkle = sparkleSprite();
    const screen = over && pad === 0;
    let dpr = screenDpr;
    let W = 0;
    let H = 0;
    let X = 0;
    let Y = 0;
    let R = 0;
    let CW = 0;
    let CH = 0;
    let wait = 0;
    let K = 1;
    let band = 0;
    let skip = 0;
    let bulbs: Bulb[] = [];
    let baubles: Bauble[] = [];
    let sprites: Sprites[] = [];
    let ornaments: Ornament[] = [];
    let lv = new Float32Array(0);
    let gm = new Float32Array(0);
    let wd = 7.8;
    let len = 12.8;
    let sl = 3.4;
    let wire: Layer = layer(1, 1, 1);
    let glow: Layer = layer(1, 1, 1);
    let born = -1;
    let flareAt = 0;
    let flareI = -1;
    let flareNext = 2;
    let seen = pulseRef.current;
    let modeCur = 0;
    let modePrev = 0;
    let fadeStart = -100;
    let fadeDur = 1;
    let nextAt = 0;
    let loop: Loop | null = null;

    const place = (x: number, y: number, a: number) => {
      const co = Math.cos(a) * dpr;
      const si = Math.sin(a) * dpr;
      ctx.setTransform(co, si, -si, co, x * dpr, y * dpr);
    };

    const blit = (c: HTMLCanvasElement) => {
      if (!band || band * 2 >= CW) {
        ctx.drawImage(c, 0, 0, CW, CH);
        return;
      }
      const b = band;
      const f = c.width / CW;
      ctx.drawImage(c, 0, 0, c.width, b * f, 0, 0, CW, b);
      ctx.drawImage(c, 0, b * f, b * f, c.height - b * f, 0, b, b, CH - b);
      ctx.drawImage(c, (CW - b) * f, b * f, b * f, c.height - b * f, CW - b, b, b, CH - b);
    };

    const advance = (s: number, dur: number) => {
      modePrev = modeCur;
      modeCur = (modeCur + 1) % MODES;
      fadeStart = s;
      fadeDur = dur;
      nextAt = s + rnd(8, 10);
    };

    const build = () => {
      CW = W + 2 * pad;
      CH = H + 2 * pad;
      bulbs = [];
      baubles = [];
      const art = over && (pad >= 8 || screen);
      wire = layer(art ? CW : 1, art ? CH : 1, dpr);
      glow = layer(art ? CW : 1, art ? CH : 1, dpr);
      if (!over) {
        const rim = rimOf(pad, pad, W, H, Math.min(R, W / 2, H / 2));
        const count = Math.max(3, Math.round(5 * density));
        for (let i = 0; i < count; i++) {
          const [ex, ey, nx, ny] = rim.at(Math.random() * rim.P);
          const d = rnd(6, Math.min(W, H) * 0.3);
          bulbs.push({ x: ex + nx * d, y: ey + ny * d, nx, ny, c: i % COLOURS.length, a: 0, wx: 0, wy: 0, rx: 0, ry: 0, rim: false });
        }
        return;
      }
      if (!art) return;

      let k = screen ? Math.min(1.7, Math.max(0.85, Math.min(W, H) / 600)) : Math.min(1.6, Math.max(1, Math.max(W, H) / 260)) * Math.min(1.3, Math.max(0.8, size / 1.6));
      if (!screen) k = Math.min(k, (pad - 3) / 25);
      K = k;
      band = 0;
      wd = 7.8 * k;
      len = 12.8 * k;
      sl = 3.4 * k;
      const sw = wd * 0.58;
      sprites = COLOURS.map((c) => bulbSprites(c, wd, len, sw));
      const pu = Math.max(1.5, dpr * k * 1.3);
      ornaments = (["gold", "red", "silver"] as const).map((kind) => ornamentSprite(kind, pu));
      const sprigs = Array.from({ length: 8 }, (_, i) => sprigSprite(i >= 6 ? ([55, 130, 78] as Rgb) : GREENS[i % GREENS.length]!, i >= 6 ? [150, 214, 160] : null, pu, i));
      const small = !screen && Math.max(W, H) < 150;
      const spacing = 32 * k;
      const gap = screen ? 8 : 0;
      const hostTop = host.getBoundingClientRect().top;
      let headY = 0;
      if (screen) for (const el of Array.from(document.querySelectorAll(".rw-top > *"))) headY = Math.max(headY, el.getBoundingClientRect().bottom - hostTop + 4);
      const topY = screen ? Math.min(Math.max(gap, headY), H * 0.2) : gap;
      if (screen) band = Math.ceil(topY + Math.max(10, Math.min(W, H) * 0.04) + 60 * k + 20);
      const sagCover = 9 * k;
      const lift = sagCover + 3.5 * k;
      const gc = 7.5 * k;
      const hw = (screen ? 4.2 : 5.5) * k;
      const rr = Math.min(R, W / 2, H / 2);
      const round = !screen && R >= Math.min(W, H) / 2 - 1;
      const rim = screen ? rimOf(gap, topY, W - 2 * gap, H - gap - topY, Math.max(0, Math.min(R, (W - 2 * gap) / 2, (H - gap - topY) / 2))) : rimOf(pad, pad, W, H, rr);

      const runs: { a: number; b: number; sag: number; swags: number }[] = [];
      if (screen) {
        const w = W - 2 * gap;
        const h = H - gap - topY;
        const top = Math.max(2, Math.round(w / 260));
        const side = Math.max(2, Math.round((h * 0.7) / 240));
        const sides = W >= 600;
        if (sides) runs.push({ a: 2 * w + 1.3 * h, b: 2 * w + 2 * h, sag: 0.1, swags: side });
        runs.push({ a: rim.P, b: rim.P + w, sag: 0.13, swags: top });
        if (sides) runs.push({ a: w, b: w + 0.7 * h, sag: 0.1, swags: side });
      } else runs.push({ a: 0, b: rim.P, sag: 0, swags: Math.max(4, Math.round(rim.P / (3 * spacing))) });

      const g = wire.ctx;
      g.lineJoin = "round";
      g.lineCap = "butt";
      const swags: Swag[] = [];
      const anchors: [number, number][] = [];
      const placed: Bulb[] = [];
      const tufts: Frame[] = [];
      const starts: number[] = [];
      const lows: [number, number][] = [];
      let order = 0;
      const lambda = 5.5 * k;
      const amp = 0.7 * k;
      for (const run of runs) {
        const span = (run.b - run.a) / run.swags;
        for (let s = 0; s < run.swags; s++) {
          const u0 = run.a + s * span;
          const sag = screen ? Math.min(Math.max(10, Math.min(W, H) * 0.04) * (run.sag > 0.12 ? 1 : 0.5), span * run.sag * 1.6) : sagCover;
          const pt = (t: number): Frame => {
            const [x, y, nx, ny] = rim.at(u0 + t * span);
            const d = screen ? sag * 4 * t * (1 - t) : sag * 4 * t * (1 - t) - lift;
            return [x + nx * d, y + ny * d, nx, ny];
          };
          const steps = Math.max(10, Math.ceil(span / 2));
          const pts: Swag["pts"] = [];
          let run0 = 0;
          for (let i = 0; i <= steps; i++) {
            const [x, y, nx, ny] = pt(i / steps);
            const prev = pts[i - 1];
            if (prev) run0 += Math.hypot(x - prev.x, y - prev.y);
            pts.push({ x, y, nx, ny, s: run0 });
          }
          swags.push({ pts });
          starts.push(u0);
          anchors.push([pts[0]!.x, pts[0]!.y]);
          const nT = screen ? Math.max(2, Math.round(span / (70 * k))) : 3;
          for (let j = 0; j < nT + (screen && s === run.swags - 1 ? 1 : 0); j++) tufts.push(pt(j / nT));
          const n = screen ? Math.max(2, Math.round(span / spacing)) : 3;
          const skip = screen ? (n % 2 ? (n - 1) / 2 : -1) : -1;
          if (screen) {
            const [lx, ly] = pt(0.5);
            lows.push([lx, ly]);
          }
          for (let i = 0; i < n; i++) {
            if (i === skip) continue;
            const t = (i + 0.5) / n;
            const [x, y, nx, ny] = pt(t);
            const d = screen ? sag * 4 * t * (1 - t) : sag * 4 * t * (1 - t) - lift;
            const hang = screen ? 1 : -1;
            const a = Math.atan2(ny * hang, nx * hang) - Math.PI / 2 + rnd(-0.2, 0.2);
            const h = sl + len * 0.5;
            placed.push({ x: x - Math.sin(a) * h, y: y + Math.cos(a) * h, nx, ny, c: order++ % COLOURS.length, a, wx: x, wy: y, rx: x - nx * d, ry: y - ny * d, rim: !screen });
          }
        }
      }

      const ribs: Rib[] = [];
      if (screen) {
        for (const sg of swags) {
          const st = Math.max(1, Math.round((1.5 * k) / 2));
          const p: RibPoint[] = [];
          for (let i = 0; i < sg.pts.length; i += st) {
            const a = sg.pts[Math.max(0, i - 1)]!;
            const b = sg.pts[Math.min(sg.pts.length - 1, i + 1)]!;
            const m = Math.hypot(b.x - a.x, b.y - a.y) || 1;
            const tx = (b.x - a.x) / m;
            const ty = (b.y - a.y) / m;
            const up = -tx <= 0;
            p.push({ x: sg.pts[i]!.x, y: sg.pts[i]!.y, ox: up ? ty : -ty, oy: up ? -tx : tx });
          }
          ribs.push({ p, closed: false });
        }
      } else {
        const nS = Math.ceil(rim.P / (1.4 * k));
        const p: RibPoint[] = [];
        for (let i = 0; i < nS; i++) {
          const [x, y, nx, ny] = rim.at((rim.P * i) / nS);
          p.push({ x: x - nx * gc, y: y - ny * gc, ox: -nx, oy: -ny });
        }
        ribs.push({ p, closed: true });
      }

      const clipped = (fn: () => void) => {
        g.save();
        if (!screen) {
          g.beginPath();
          g.rect(-8, -8, CW + 16, CH + 16);
          rrPath(g, pad, pad, W, H, rr);
          g.clip("evenodd");
        }
        fn();
        g.restore();
      };
      const sprig = (sp: Spr, x: number, y: number, ang: number, sc: number) => {
        g.save();
        g.translate(x, y);
        g.rotate(ang);
        const uk = k * sc;
        g.drawImage(sp.c, -0.5 * uk, (-sp.hu / 2) * uk, sp.wu * uk, sp.hu * uk);
        g.restore();
      };

      clipped(() => {
        g.lineCap = "round";
        for (const [wdt, col] of [
          [hw * 1.7, "#0a2214"],
          [hw * 1.05, "#12361f"],
        ] as const) {
          for (const rib of ribs) {
            g.beginPath();
            rib.p.forEach((p, i) => (i ? g.lineTo(p.x, p.y) : g.moveTo(p.x, p.y)));
            if (rib.closed) g.closePath();
            g.strokeStyle = col;
            g.lineWidth = wdt;
            g.stroke();
          }
        }
        g.lineCap = "butt";
        for (const rib of ribs) {
          for (const p of rib.p) {
            for (let j = 0; j < 3; j++) {
              const l = rnd(-hw * 0.75, hw * 0.75);
              const at = Math.atan2(p.ox, -p.oy);
              const delta = rnd(0.1, 0.7);
              const sg = l >= 0 ? 1 : -1;
              const ang = Math.random() < 0.5 ? at - sg * delta : at + Math.PI + sg * delta;
              sprig(sprigs[Math.min(5, Math.floor(Math.random() ** 1.5 * 6))]!, p.x + p.ox * l, p.y + p.oy * l, ang, rnd(0.8, 1.25));
            }
            if (Math.random() < 0.34) {
              const l = rnd(hw * 0.1, hw * 0.8);
              const at = Math.atan2(p.ox, -p.oy);
              const ang = Math.random() < 0.5 ? at - rnd(0.1, 0.6) : at + Math.PI + rnd(0.1, 0.6);
              sprig(sprigs[6 + (Math.random() < 0.5 ? 0 : 1)]!, p.x + p.ox * l, p.y + p.oy * l, ang, rnd(0.75, 1.1));
            }
          }
        }
      });

      for (const sg of swags) {
        const pts = sg.pts;
        const at = (p: (typeof pts)[number], sign: number): [number, number] => {
          const o = sign * amp * Math.sin((TAU * p.s) / lambda);
          return [p.x + p.nx * o, p.y + p.ny * o];
        };
        const strand = (sign: number, colour: string, width: number, from = 0, to = pts.length - 1) => {
          g.beginPath();
          for (let i = from; i <= to; i++) {
            const [x, y] = at(pts[i]!, sign);
            if (i === from) g.moveTo(x, y);
            else g.lineTo(x, y);
          }
          g.strokeStyle = colour;
          g.lineWidth = width;
          g.stroke();
        };
        g.lineCap = "round";
        strand(0, "rgba(0,0,0,0.5)", 3.4 * k);
        g.lineCap = "butt";
        const dark = "#17482b";
        const light = "#4c9a5e";
        strand(1, dark, 1.35 * k);
        strand(-1, light, 1.35 * k);
        for (let i = 0; i < pts.length - 1; i++) {
          const top = Math.cos((TAU * pts[i]!.s) / lambda) > 0;
          strand(top ? 1 : -1, top ? dark : light, 1.35 * k, i, i + 1);
        }
      }
      for (const [x, y] of anchors) {
        g.fillStyle = "#c19a45";
        g.beginPath();
        g.arc(x, y, 2 * k, 0, TAU);
        g.fill();
        g.fillStyle = "rgba(255,240,190,0.7)";
        g.beginPath();
        g.arc(x - 0.5 * k, y - 0.5 * k, 0.7 * k, 0, TAU);
        g.fill();
      }

      clipped(() => {
        for (const [x, y, nx, ny] of tufts) {
          const base = Math.atan2(ny, nx);
          for (let j = 0; j < 6; j++) {
            const ang = base + (j % 2 ? 0 : Math.PI) + rnd(-0.85, 0.85);
            sprig(sprigs[Math.floor(Math.random() * 6)]!, x + rnd(-1.6, 1.6) * k, y + rnd(-1.6, 1.6) * k, ang, rnd(0.6, 0.95));
          }
        }
        {
          for (const rib of ribs) {
            for (const p of rib.p) {
              const w = Math.max(0, -p.oy);
              if (w < 0.3 || Math.random() > w * 0.6) continue;
              for (let j = 0; j < 2; j++) {
                const l = hw * rnd(0.3, 0.92);
                const x = p.x + p.ox * l;
                const y = p.y + p.oy * l;
                g.fillStyle = "rgba(236,244,255,0.28)";
                g.beginPath();
                g.ellipse(x, y, rnd(1.6, 2.6) * k, rnd(0.9, 1.4) * k, rnd(-0.4, 0.4), 0, TAU);
                g.fill();
                g.fillStyle = `rgba(248,251,255,${rnd(0.65, 0.95)})`;
                g.beginPath();
                g.ellipse(x, y - 0.2 * k, rnd(0.6, 1.4) * k, rnd(0.35, 0.75) * k, rnd(-0.4, 0.4), 0, TAU);
                g.fill();
              }
            }
          }
        }
      });

      for (const b of placed) {
        g.save();
        g.translate(b.wx, b.wy);
        g.rotate(b.a);
        g.fillStyle = "#c19a45";
        g.fillRect(-sw * 0.62, -0.5 * k, sw * 1.24, 1.5 * k);
        g.fillStyle = "#1c4a2c";
        g.fillRect(-sw / 2, 0.8 * k, sw, sl - 0.8 * k);
        g.fillStyle = "rgba(255,255,255,0.18)";
        g.fillRect(-sw / 2, 0.8 * k, sw * 0.25, sl - 0.8 * k);
        g.fillStyle = "#c19a45";
        g.fillRect(-sw * 0.56, sl - 0.9 * k, sw * 1.12, 0.9 * k);
        g.restore();
        bulbs.push(b);
      }

      const garlandAt = (u: number): [number, number, number, number] => {
        const [x, y, nx, ny] = rim.at(u);
        return [x - nx * gc, y - ny * gc, -nx, -ny];
      };

      const sW = W - 2 * rr;
      const sH = H - 2 * rr;
      const arc = (Math.PI * rr) / 2;
      const uTR = sW + arc;
      const uBR = sW + arc + sH + arc;
      const uBL = uBR + sW;
      const uTL = rim.P - arc;
      const arcMid = [sW + arc * 0.5, sW + arc + sH + arc * 0.5, uBL + arc * 0.5, rim.P - arc * 0.5];
      const sideOk = sH >= 14 * k;
      const botOk = sW >= 14 * k;
      const th = (screen ? 6 : 3.5) * k;
      const addBauble = (u: number, dir: "down" | "out", sc: number) => {
        const [x, y, ox, oy] = garlandAt(u);
        baubles.push({ x, y, a0: dir === "down" ? 0 : Math.atan2(-ox, oy), v: baubles.length % KINDS.length, sc, ph: rnd(0, TAU), th });
      };
      if (screen) {
        for (const [x, y] of lows) baubles.push({ x, y, a0: 0, v: baubles.length % KINDS.length, sc: 1, ph: rnd(0, TAU), th });
      } else if (round) {
        if (small) {
          addBauble(arcMid[0]!, "out", 1);
          addBauble(arcMid[2]!, "out", 1);
        } else {
          for (let i = 0; i < 4; i++) addBauble(i * arc, "out", 1);
        }
      } else if (small) {
        addBauble(sideOk ? uTR : arcMid[0]!, "down", 1);
        addBauble(botOk ? uBL : arcMid[2]!, "down", 1);
      } else {
        addBauble(sideOk ? uTL : arcMid[3]!, "down", 1);
        addBauble(sideOk ? uTR : arcMid[0]!, "down", 1);
        addBauble(botOk ? uBR : arcMid[1]!, "down", 1);
        addBauble(botOk ? uBL : arcMid[2]!, "down", 1);
        if (W >= 260 && botOk) {
          addBauble(uBR + sW * 0.3, "down", 0.8);
          addBauble(uBR + sW * 0.7, "down", 0.8);
        }
        if (H >= 260 && sideOk) {
          addBauble(uTR + sH * 0.55, "down", 0.8);
          addBauble(uTL - sH * 0.55, "down", 0.8);
        }
      }

      if (!screen && !small) {
        const holly = hollySprite(pu);
        const hollies = [3, 1];
        for (const i of hollies) {
          const [x, y, ox, oy] = garlandAt(arcMid[i]!);
          g.save();
          g.translate(x, y);
          g.rotate(Math.atan2(oy, ox));
          const uk = k * 1.25;
          g.drawImage(holly.c, (-holly.wu / 2) * uk, (-holly.hu / 2) * uk, holly.wu * uk, holly.hu * uk);
          g.restore();
        }
        if (!round && W >= 200) {
          const uc = rr + sW / 2;
          let best = starts[0] ?? 0;
          for (const u of starts) if (Math.abs(u - uc) < Math.abs(best - uc)) best = u;
          const [x, y] = garlandAt(best);
          const R1 = 5.2 * k;
          const R2 = 2.3 * k;
          const cx = x;
          const cyy = y - 1.5 * k;
          g.beginPath();
          for (let i = 0; i < 10; i++) {
            const r = i % 2 ? R2 : R1;
            const a = -Math.PI / 2 + (i * Math.PI) / 5;
            if (i) g.lineTo(cx + Math.cos(a) * r, cyy + Math.sin(a) * r);
            else g.moveTo(cx + Math.cos(a) * r, cyy + Math.sin(a) * r);
          }
          g.closePath();
          const gr = g.createLinearGradient(cx - R1, cyy - R1, cx + R1, cyy + R1);
          gr.addColorStop(0, "#fff0a8");
          gr.addColorStop(0.5, "#f2bd3a");
          gr.addColorStop(1, "#a8730d");
          g.fillStyle = gr;
          g.fill();
          g.lineWidth = 0.5 * k;
          g.strokeStyle = "rgba(90,55,5,0.7)";
          g.lineJoin = "round";
          g.stroke();
          g.fillStyle = "rgba(255,255,230,0.85)";
          g.beginPath();
          g.arc(cx - R1 * 0.18, cyy - R1 * 0.22, 0.7 * k, 0, TAU);
          g.fill();
        }
      }

      const gl = glow.ctx;
      gl.strokeStyle = "rgba(244,178,72,1)";
      gl.lineWidth = screen ? 4 : 2;
      gl.shadowColor = "rgba(244,178,72,1)";
      gl.shadowBlur = screen ? Math.min(70, Math.min(W, H) * 0.08) : pad * 0.45;
      roundRect(gl, screen ? 0 : pad, screen ? 0 : pad, W, H, screen ? 0 : R);
      gl.stroke();
      if (!screen) {
        gl.globalCompositeOperation = "destination-out";
        gl.shadowBlur = 0;
        roundRect(gl, pad, pad, W, H, R);
        gl.fill();
        gl.globalCompositeOperation = "source-over";
      }
    };

    const fit = () => {
      const { x, y, w, h, r } = hostShape(host);
      if (!w || !h || (w === W && h === H && x === X && y === Y && r === R)) return;
      W = w;
      H = h;
      X = x;
      Y = y;
      R = r;
      dpr = W * H > 500_000 ? 1 : screenDpr;
      cv.style.left = `${x - pad}px`;
      cv.style.top = `${y - pad}px`;
      cv.style.width = `${w + 2 * pad}px`;
      cv.style.height = `${h + 2 * pad}px`;
      cv.width = Math.round((W + 2 * pad) * dpr);
      cv.height = Math.round((H + 2 * pad) * dpr);
      build();
      lv = new Float32Array(bulbs.length);
      gm = new Float32Array(bulbs.length);
      born = -1;
      loop?.restart();
    };
    fit();
    const stopSize = observeSize(host, () => {
      window.clearTimeout(wait);
      wait = window.setTimeout(fit, 150);
    });

    const softLevel = (i: number, s: number) => {
      const wave = 0.5 + 0.5 * Math.sin(TAU * (s / 5.5 - (i * 3) / 13));
      const slow = 0.5 + 0.5 * Math.sin(s * 0.9 + i * 6.3);
      return 0.62 + 0.36 * wave ** 1.5 + 0.1 * slow;
    };

    loop = createLoop(
      cv,
      (now) => {
        const s = now / 1000;
        if (born < 0) {
          born = s;
          nextAt = s + rnd(8, 10);
          fadeStart = -100;
        }
        const quiet = tier === "lite" || Math.min(W, H) < 48;
        const fade = quiet ? 1 : Math.min(1, (s - born) / 1.2);
        if (screen && fade >= 1 && W * H > 500_000 && ++skip % 2) return;
        if (pulseRef.current !== seen) {
          seen = pulseRef.current;
          if (screen) advance(s, 0.5);
        }
        if (!quiet && over && s >= nextAt) advance(s, 1.6);
        if (!quiet && over && s > flareNext && bulbs.length) {
          flareI = Math.floor(Math.random() * bulbs.length);
          flareAt = s;
          flareNext = s + rnd(2.5, 5.5);
        }

        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        if (band && band * 2 < CW) {
          ctx.clearRect(0, 0, CW, band);
          ctx.clearRect(0, band, band, CH - band);
          ctx.clearRect(CW - band, band, band, CH - band);
        } else ctx.clearRect(0, 0, CW, CH);
        ctx.globalCompositeOperation = "source-over";
        if (over && glow.c.width > 1) {
          ctx.globalAlpha = fade * (quiet ? 0.14 : 0.14 + 0.04 * Math.sin(s * 0.8)) * (screen ? 1.3 : 1);
          blit(glow.c);
        }
        ctx.globalAlpha = 1;
        if (over && wire.c.width > 1) {
          ctx.globalAlpha = fade;
          blit(wire.c);
        }

        const mw = quiet ? 1 : smooth(fadeStart, fadeStart + fadeDur, s);
        for (let i = 0; i < bulbs.length; i++) {
          const b = bulbs[i]!;
          if (!over) {
            lv[i] = quiet ? 0.85 : softLevel(i, s);
            continue;
          }
          if (quiet) {
            lv[i] = 1;
            gm[i] = 0;
            continue;
          }
          const white = b.c === COLOURS.length - 1;
          const gl = glintOf(i, s, white);
          const pv = modePrev === 4 ? 0.5 + 0.55 * gl : modeLevel(modePrev, i, s);
          const cu = modeCur === 4 ? 0.5 + 0.55 * gl : modeLevel(modeCur, i, s);
          const fl = i === flareI ? Math.exp(-(s - flareAt) / 0.45) * 0.7 : 0;
          lv[i] = Math.min(1.7, pv + (cu - pv) * mw + fl);
          gm[i] = gl * ((modeCur === 4 ? mw : 0) + (modePrev === 4 ? 1 - mw : 0));
        }

        ctx.globalCompositeOperation = "lighter";
        for (let i = 0; i < bulbs.length; i++) {
          const b = bulbs[i]!;
          const level = lv[i]! * fade;
          const lit = Math.min(1, level);
          if (over) {
            const sway = quiet ? 0 : 0.05 * Math.sin(s * 0.85 - b.wx * 0.02 + b.wy * 0.013);
            const a = b.a + sway;
            const h = sl + len * 0.5;
            const x = b.wx - Math.sin(a) * h;
            const y = b.wy + Math.cos(a) * h;
            const hs = len * (1.15 + 0.55 * level);
            ctx.globalAlpha = Math.min(1, 0.16 + 0.84 * lit ** 1.3 + Math.max(0, level - 1) * 0.5);
            ctx.drawImage(halos[b.c]!, x - hs, y - hs, hs * 2, hs * 2);
            const sp = 8.5 * K;
            ctx.globalAlpha = Math.min(1, lit * 0.45);
            ctx.drawImage(halos[b.c]!, b.wx - sp, b.wy - sp, sp * 2, sp * 2);
            if (b.rim) {
              const ex = b.rx - b.nx * 2.5 * K;
              const ey = b.ry - b.ny * 2.5 * K;
              ctx.globalAlpha = Math.min(1, lit * 0.26);
              ctx.drawImage(halos[b.c]!, ex - sp, ey - sp, sp * 2, sp * 2);
            }
          } else {
            const hs = Math.max(2, Math.min(GLOW_R * (0.8 + 0.3 * level), b.x, b.y, CW - b.x, CH - b.y));
            ctx.globalAlpha = Math.min(1, lit * 0.6);
            ctx.drawImage(halos[b.c]!, b.x - hs, b.y - hs, hs * 2, hs * 2);
          }
        }
        ctx.globalCompositeOperation = "source-over";
        if (over) {
          for (let i = 0; i < bulbs.length; i++) {
            const b = bulbs[i]!;
            const lit = Math.min(1, lv[i]! * fade);
            const sway = quiet ? 0 : 0.05 * Math.sin(s * 0.85 - b.wx * 0.02 + b.wy * 0.013);
            const sp = sprites[b.c]!;
            place(b.wx, b.wy, b.a + sway);
            ctx.globalAlpha = fade;
            ctx.drawImage(sp.dim, -sp.w / 2, sl - 0.3, sp.w, sp.h);
            if (lit < 0.02) continue;
            ctx.globalAlpha = lit;
            ctx.drawImage(sp.on, -sp.w / 2, sl - 0.3, sp.w, sp.h);
          }
          ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
          if (!quiet) {
            ctx.globalCompositeOperation = "lighter";
            for (let i = 0; i < bulbs.length; i++) {
              const q = gm[i]!;
              if (q < 0.05) continue;
              const b = bulbs[i]!;
              const a = b.a + 0.05 * Math.sin(s * 0.85 - b.wx * 0.02 + b.wy * 0.013);
              const h = sl + len * 0.5;
              const gs = len * 2.4 * Math.sqrt(q);
              ctx.globalAlpha = Math.min(1, q * 1.1) * fade;
              ctx.drawImage(sparkle, b.wx - Math.sin(a) * h - gs / 2, b.wy + Math.cos(a) * h - gs / 2, gs, gs);
            }
            ctx.globalCompositeOperation = "source-over";
          }
          for (const o of baubles) {
            const orn = ornaments[o.v % ornaments.length]!;
            const swing = quiet ? 0 : 0.13 * Math.sin(s * 1.05 + o.ph) + 0.035 * Math.sin(s * 2.4 + o.ph * 2);
            place(o.x, o.y, o.a0 + swing);
            const uk = K * o.sc;
            ctx.globalAlpha = fade;
            ctx.strokeStyle = "rgba(222,200,140,0.8)";
            ctx.lineWidth = 0.6 * K;
            ctx.beginPath();
            ctx.moveTo(0, 0);
            ctx.lineTo(0, o.th);
            ctx.stroke();
            ctx.drawImage(orn.c, (-orn.wu * uk) / 2, o.th, orn.wu * uk, orn.hu * uk);
            if (quiet) continue;
            const period = 4.5 + (o.ph / TAU) * 2.5;
            const t = ((s + o.ph * 3) % period) / period;
            if (t < 0.35) {
              const u = t / 0.35;
              const ang = -2.5 + 1.9 * u;
              const r = orn.rb * 0.62 * uk;
              const gs = 3.6 * uk;
              ctx.globalCompositeOperation = "lighter";
              ctx.globalAlpha = Math.sin(Math.PI * u) * 0.85 * fade;
              ctx.drawImage(sparkle, Math.cos(ang) * r - gs / 2, o.th + orn.cy * uk + Math.sin(ang) * r - gs / 2, gs, gs);
              ctx.globalCompositeOperation = "source-over";
            }
          }
          ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        }
        ctx.globalAlpha = 1;
        if (quiet) return false;
      },
    );
    return () => {
      loop?.dispose();
      stopSize();
      window.clearTimeout(wait);
      for (const l of [wire, glow]) {
        l.c.width = 0;
        l.c.height = 0;
      }
    };
  }, [pad, size, over, tier]);

  return (
    <canvas
      ref={ref}
      aria-hidden="true"
      data-fx="lights"
      style={{ position: "absolute", left: -pad, top: -pad, width: `calc(100% + ${2 * pad}px)`, height: `calc(100% + ${2 * pad}px)`, pointerEvents: "none", zIndex: behind ? -1 : 0 }}
    />
  );
}
