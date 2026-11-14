import { useEffect, useRef } from "react";
import { TAU, context2d, createLoop, observeSize, type Loop } from "./loop";
import { hostShape, layer, rnd, roundRect } from "./cardFx";
import { TIER_POINTS, usePerfTier } from "./perf";
import type { MothSwarmProps } from "./MothSwarm";

type Seg = {
  x0: number;
  y0: number;
  x1: number;
  y1: number;
  w: number;
  t: number;
  out: boolean;
};
type Tip = { x: number; y: number; p: number; f: number; r: number };
type Crackle = { segs: Seg[]; at: number; drawn: number; end: number };
type Mote = {
  x: number;
  y: number;
  vx: number;
  vy: number;
  life: number;
  span: number;
  r: number;
  p: number;
  c: string;
};

const GROW_S = 3.2;
const CRACKLES = 14;
const STEP = 2.4;


const ICE: readonly (readonly [number, number, number])[] = [
  [120, 232, 255],
  [70, 130, 255],
  [165, 135, 255],
  [100, 240, 205],
];

const pick = () => ICE[Math.floor(Math.random() * ICE.length)]!;

function tint(x: number, y: number, a: number) {
  const u = (Math.sin(x * 0.011 + y * 0.007) + Math.sin(y * 0.017 - x * 0.005) + 2) / 4;
  const f = u * (ICE.length - 1);
  const i = Math.min(ICE.length - 2, Math.floor(f));
  const m = f - i;
  const [p, q] = [ICE[i]!, ICE[i + 1]!];
  const c = p.map((v, k) => Math.round(v + (q[k]! - v) * m));
  return `rgba(${c[0]},${c[1]},${c[2]},${a})`;
}

const STAR_TINTS = 16;
const STAR_PX = 64;
const starSprites = new Map<number, HTMLCanvasElement>();

function tintBucket(x: number, y: number) {
  const u = (Math.sin(x * 0.011 + y * 0.007) + Math.sin(y * 0.017 - x * 0.005) + 2) / 4;
  return Math.min(STAR_TINTS - 1, Math.round(u * (STAR_TINTS - 1)));
}

function starSprite(b: number): HTMLCanvasElement {
  const hit = starSprites.get(b);
  if (hit) return hit;
  const c = document.createElement("canvas");
  c.width = c.height = STAR_PX;
  const g = c.getContext("2d");
  if (g) {
    const h = STAR_PX / 2;
    const f = (b / (STAR_TINTS - 1)) * (ICE.length - 1);
    const i = Math.min(ICE.length - 2, Math.floor(f));
    const m = f - i;
    const [p, q] = [ICE[i]!, ICE[i + 1]!];
    const col = p.map((v, k) => Math.round(v + (q[k]! - v) * m));
    const gr = g.createRadialGradient(h, h, 0, h, h, h);
    gr.addColorStop(0, "rgba(255,255,255,1)");
    gr.addColorStop(0.25, `rgba(${col[0]},${col[1]},${col[2]},0.6)`);
    gr.addColorStop(0.6, "rgba(120,90,255,0.2)");
    gr.addColorStop(1, "rgba(120,90,255,0)");
    g.fillStyle = gr;
    g.fillRect(0, 0, STAR_PX, STAR_PX);
  }
  starSprites.set(b, c);
  return c;
}

/** Frost ferns: a stem creeping in from the edge, feathered with side shoots at the ice's sixty degrees. */
function fern(
  out: Seg[],
  tips: Tip[],
  x: number,
  y: number,
  a: number,
  len: number,
  w: number,
  t0: number,
  level: number,
  curl: number,
  outside = false,
  grain = 1,
) {
  const step = STEP * grain;
  const n = Math.max(2, Math.round(len / step));
  let nextShoot = rnd(3, 6) * grain;
  for (let i = 0; i < n; i++) {
    a += (Math.random() - 0.5) * 0.14 + curl;
    const x1 = x + Math.cos(a) * step;
    const y1 = y + Math.sin(a) * step;
    const k = i / n;
    out.push({
      x0: x,
      y0: y,
      x1,
      y1,
      w: w * (1 - k * 0.75),
      t: t0 + i * step,
      out: outside,
    });
    x = x1;
    y = y1;
    nextShoot -= step;
    if (level < (grain > 1.5 ? 2 : 3) && nextShoot <= 0 && k < 0.85) {
      const left = (len - i * step) * rnd(0.32, 0.55) * (level ? 0.8 : 1);
      if (left > step * 2) {
        const o = Math.PI / 3 + rnd(-0.15, 0.15);
        fern(
          out,
          tips,
          x,
          y,
          a - o,
          left,
          w * 0.6,
          t0 + i * step,
          level + 1,
          -curl * 0.5,
          outside,
          grain,
        );
        if (Math.random() < 0.85)
          fern(
            out,
            tips,
            x,
            y,
            a + o,
            left * rnd(0.7, 1),
            w * 0.6,
            t0 + i * step,
            level + 1,
            -curl * 0.5,
            outside,
            grain,
          );
      }
      nextShoot = rnd(3, 6) * grain * (1 + level * 0.5);
    }
  }
  if (Math.random() < 0.3)
    tips.push({ x, y, p: rnd(0, TAU), f: rnd(0.5, 1.4), r: rnd(3, 7) });
}

/** Arctic's stand-in for the moths: the card freezes over. Fern frost creeps in from its edges onto the art and rime bristles out past them, a frosted crust gathers in the corners, the art goes cold under it, a glow breathes round the card, glints run across the ice, ice dust glitters off its edges, and every few seconds a fresh frond crackles in with a flash at its tip. */
export function FrostCanvas({ pad = 44, size = 1.6, over = false, pulse = 0 }: MothSwarmProps) {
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
    let dpr = screenDpr;
    let big = false;
    let X = 0;
    let Y = 0;
    let wait = 0;
    const density = Math.max(0.45, TIER_POINTS[tier]) * (size / 1.6);
    let W = 0;
    let H = 0;
    let CW = 0;
    let CH = 0;
    let R = 0;
    let segs: Seg[] = [];
    let tips: Tip[] = [];
    let motes: Mote[] = [];
    let crackle: Crackle | null = null;
    let crackles = 0;
    let seen = pulseRef.current;
    let asked = false;
    let nextCrackle = 0;
    let D = 1;
    let grain = 1;
    let skip = 0;
    let drawn = 0;
    let tMax = 1;
    let born = -1;
    let last = 0;
    let ice = layer(1, 1, dpr);
    let rime = layer(1, 1, dpr);
    let crust = layer(1, 1, dpr);
    let halo = layer(1, 1, dpr);
    let sheen = layer(1, 1, dpr);
    let bloom = layer(1, 1, 1);
    let still = layer(1, 1, dpr);
    let dirty = true;
    let sheenTick = 1;
    let loop: Loop | null = null;

    const build = () => {
      CW = W + 2 * pad;
      CH = H + 2 * pad;
      D = pad === 0 ? Math.min(Math.min(W, H) * (Math.min(W, H) < 600 ? 0.11 : 0.15), 130) : Math.min(Math.min(W, H) * 0.22, 90);
      grain = pad === 0 ? Math.max(1, D / 48) : 1;
      segs = [];
      tips = [];
      const seeds: [number, number, number, number][] = [];
      const per = Math.round(((2 * (W + H)) / (pad === 0 ? 6 : 9)) * density);
      for (let i = 0; i < per; i++) {
        const u = Math.random() * 2 * (W + H);
        const deep = Math.random() ** 2.2;
        const len = D * (0.25 + deep * 1.05);
        if (u < W) seeds.push([pad + u, pad + 0.5, Math.PI / 2, len]);
        else if (u < W + H)
          seeds.push([pad + W - 0.5, pad + u - W, Math.PI, len]);
        else if (u < 2 * W + H)
          seeds.push([
            pad + 2 * W + H - u,
            pad + H - 0.5,
            -Math.PI / 2,
            len * 0.8,
          ]);
        else seeds.push([pad + 0.5, pad + 2 * (W + H) - u, 0, len]);
      }
      const corners: [number, number, number][] = [
        [pad, pad, Math.PI / 4],
        [pad + W, pad, (3 * Math.PI) / 4],
        [pad + W, pad + H, (-3 * Math.PI) / 4],
        [pad, pad + H, -Math.PI / 4],
      ];
      for (const [x, y, a] of corners)
        for (let j = 0; j < Math.round(5 * density) + 2; j++)
          seeds.push([
            x + Math.cos(a) * R * 0.4,
            y + Math.sin(a) * R * 0.4,
            a + rnd(-0.7, 0.7),
            D * rnd(0.8, 1.9),
          ]);
      for (const [x, y, a, len] of seeds)
        fern(
          segs,
          tips,
          x,
          y,
          a + rnd(-0.45, 0.45),
          len,
          rnd(1.1, 1.8) * Math.sqrt(grain),
          rnd(0, D * 0.5),
          0,
          rnd(-0.012, 0.012),
          false,
          grain,
        );
      const reach = Math.min(pad * 0.4, D * 0.35);
      for (const [x, y, a] of seeds)
        if (Math.random() < 0.55)
          fern(
            segs,
            tips,
            x,
            y,
            a + Math.PI + rnd(-0.5, 0.5),
            reach * rnd(0.3, 1),
            rnd(0.8, 1.2),
            D * 0.6 + rnd(0, D * 0.6),
            1,
            0,
            true,
          );
      if (!over) {
        segs = [];
        tips = [];
      }
      segs.sort((p, q) => p.t - q.t);
      if (tips.length > 1500) tips = tips.filter((_, i) => i % Math.ceil(tips.length / 1500) === 0);
      tMax = segs.length ? segs[segs.length - 1]!.t : 1;
      drawn = 0;

      ice = layer(CW, CH, dpr);
      rime = pad ? layer(CW, CH, dpr) : layer(1, 1, 1);
      rime.ctx.lineCap = "round";
      sheen = tier !== "full" || big ? layer(1, 1, dpr) : layer(CW, CH, dpr);
      still = layer(CW, CH, dpr);
      bloom = layer(CW / 5, CH / 5, 1);
      dirty = true;
      ice.ctx.save();
      roundRect(ice.ctx, pad, pad, W, H, R);
      ice.ctx.clip();
      ice.ctx.lineCap = "round";

      crust = layer(CW, CH, dpr);
      const c = crust.ctx;
      c.save();
      roundRect(c, pad, pad, W, H, R);
      c.clip();
      const chill = c.createRadialGradient(
        pad + W / 2,
        pad + H / 2,
        Math.min(W, H) * 0.3,
        pad + W / 2,
        pad + H / 2,
        Math.hypot(W, H) * 0.55,
      );
      chill.addColorStop(0, "rgba(80,150,235,0)");
      chill.addColorStop(0.55, "rgba(70,140,235,0.24)");
      chill.addColorStop(1, "rgba(16,44,122,0.62)");
      c.fillStyle = chill;
      c.fillRect(pad, pad, W, H);
      for (const [[x, y], col] of [
        [corners[Math.floor(rnd(0, 4))]!, "100,240,205"],
        [corners[Math.floor(rnd(0, 4))]!, "165,135,255"],
      ] as const) {
        const g = c.createRadialGradient(x, y, 0, x, y, D * 2.6);
        g.addColorStop(0, `rgba(${col},0.3)`);
        g.addColorStop(1, `rgba(${col},0)`);
        c.fillStyle = g;
        c.fillRect(pad, pad, W, H);
      }
      const band = D * 0.55;
      const sides: [number, number, number, number][] = [
        [pad, pad, pad, pad + band],
        [pad + W, pad, pad + W - band, pad],
        [pad, pad + H, pad, pad + H - band * 0.8],
        [pad, pad, pad + band, pad],
      ];
      for (const [x0, y0, x1, y1] of sides) {
        const g = c.createLinearGradient(x0, y0, x1, y1);
        g.addColorStop(0, "rgba(222,241,255,0.5)");
        g.addColorStop(0.35, "rgba(200,232,255,0.22)");
        g.addColorStop(1, "rgba(200,232,255,0)");
        c.fillStyle = g;
        c.fillRect(pad, pad, W, H);
      }
      for (const [x, y] of corners) {
        const g = c.createRadialGradient(x, y, 0, x, y, D * 1.5);
        g.addColorStop(0, "rgba(232,246,255,0.5)");
        g.addColorStop(0.4, "rgba(196,230,255,0.25)");
        g.addColorStop(1, "rgba(196,230,255,0)");
        c.fillStyle = g;
        c.fillRect(pad, pad, W, H);
      }
      const grains = Math.round(((2 * (W + H)) / 1.2) * density);
      for (let i = 0; i < grains; i++) {
        const u = Math.random() * 2 * (W + H);
        const d = band * 1.3 * -Math.log(1 - Math.random() * 0.98) * 0.45;
        const [x, y] =
          u < W
            ? [pad + u, pad + d]
            : u < W + H
              ? [pad + W - d, pad + u - W]
              : u < 2 * W + H
                ? [pad + 2 * W + H - u, pad + H - d]
                : [pad + d, pad + 2 * (W + H) - u];
        const r = Math.random() < 0.8 ? rnd(1.5, 6) : rnd(6, 12);
        const g = c.createRadialGradient(x, y, 0, x, y, r);
        g.addColorStop(0, `rgba(240,250,255,${rnd(0.06, 0.22).toFixed(3)})`);
        g.addColorStop(1, "rgba(240,250,255,0)");
        c.fillStyle = g;
        c.fillRect(x - r, y - r, 2 * r, 2 * r);
        if (Math.random() < 0.3) {
          c.fillStyle = `rgba(255,255,255,${rnd(0.4, 0.9).toFixed(2)})`;
          c.fillRect(x, y, rnd(0.6, 1.4), rnd(0.6, 1.4));
        }
      }
      const plates = Math.round(10 * density);
      for (let i = 0; i < plates; i++) {
        const corner = corners[i % 4]!;
        const d = rnd(4, D * 0.9);
        const a = corner[2] + rnd(-0.6, 0.6);
        const x = corner[0] + Math.cos(a) * d;
        const y = corner[1] + Math.sin(a) * d;
        const r = rnd(3, 8);
        const turn = rnd(0, TAU);
        c.beginPath();
        for (let k = 0; k < 6; k++)
          c.lineTo(
            x + Math.cos(turn + (k * TAU) / 6) * r,
            y + Math.sin(turn + (k * TAU) / 6) * r,
          );
        c.closePath();
        c.fillStyle = tint(x, y, 0.28);
        c.fill();
        c.strokeStyle = "rgba(255,255,255,0.55)";
        c.lineWidth = 0.6;
        c.stroke();
        c.beginPath();
        for (let k = 0; k < 3; k++) {
          const q = turn + (k * TAU) / 6;
          c.moveTo(x + Math.cos(q) * r, y + Math.sin(q) * r);
          c.lineTo(x - Math.cos(q) * r, y - Math.sin(q) * r);
        }
        c.strokeStyle = "rgba(255,255,255,0.3)";
        c.stroke();
      }
      c.restore();
      roundRect(
        c,
        pad + 0.75,
        pad + 0.75,
        W - 1.5,
        H - 1.5,
        Math.max(0, R - 0.75),
      );
      c.strokeStyle = "rgba(255,255,255,0.75)";
      c.lineWidth = 1.2;
      c.stroke();

      halo = pad ? layer(CW, CH, dpr) : layer(1, 1, 1);
      const h = halo.ctx;
      for (const [blur, col] of pad ? [
        [pad * 0.9, "40,90,235,0.9"],
        [pad * 0.5, "150,120,255,0.55"],
        [pad * 0.25, "120,232,255,0.95"],
      ] as const : []) {
        h.shadowColor = `rgba(${col})`;
        h.shadowBlur = blur;
        h.strokeStyle = `rgba(150,210,250,${over ? 0.55 : 0.12})`;
        h.lineWidth = 2;
        roundRect(h, pad, pad, W, H, over ? R : Math.min(W, H) * 0.3);
        h.stroke();
      }

      motes = [];
      crackle = null;
      crackles = 0;
      nextCrackle = GROW_S + rnd(2, 4);
    };

    const fit = () => {
      const { x, y, w, h, r } = hostShape(host);
      if (!w || !h || (w === W && h === H && x === X && y === Y && r === R))
        return;
      W = w;
      H = h;
      X = x;
      Y = y;
      R = r;
      big = W * H > 500_000;
      dpr = big ? 1 : screenDpr;
      cv.style.left = `${x - pad}px`;
      cv.style.top = `${y - pad}px`;
      cv.style.width = `${w + 2 * pad}px`;
      cv.style.height = `${h + 2 * pad}px`;
      cv.width = Math.round((W + 2 * pad) * dpr);
      cv.height = Math.round((H + 2 * pad) * dpr);
      build();
      born = -1;
      loop?.restart();
    };
    fit();
    const stopSize = observeSize(host, () => {
      window.clearTimeout(wait);
      wait = window.setTimeout(fit, 150);
    });

    const stroke = (s: Seg) => {
      dirty = true;
      const g = s.out ? rime.ctx : ice.ctx;
      g.strokeStyle = tint((s.x0 + s.x1) / 2, (s.y0 + s.y1) / 2, 0.42);
      g.lineWidth = s.w * 2.6;
      g.beginPath();
      g.moveTo(s.x0, s.y0);
      g.lineTo(s.x1, s.y1);
      g.stroke();
      g.strokeStyle = "rgba(248,253,255,0.95)";
      g.lineWidth = s.w * 0.6;
      g.stroke();
    };

    const grow = (thr: number) => {
      while (drawn < segs.length && segs[drawn]!.t <= thr)
        stroke(segs[drawn++]!);
    };

    const startCrackle = (s: number) => {
      const u = Math.random() * 2 * (W + H);
      const [x, y, a] =
        u < W
          ? [pad + u, pad, Math.PI / 2]
          : u < W + H
            ? [pad + W, pad + u - W, Math.PI]
            : u < 2 * W + H
              ? [pad + 2 * W + H - u, pad + H, -Math.PI / 2]
              : [pad, pad + 2 * (W + H) - u, 0];
      const out: Seg[] = [];
      fern(
        out,
        [],
        x,
        y,
        a + rnd(-0.5, 0.5),
        D * rnd(0.4, 0.8),
        rnd(1.2, 1.7),
        0,
        0,
        rnd(-0.01, 0.01),
        false,
        grain,
      );
      out.sort((p, q) => p.t - q.t);
      crackle = {
        segs: out,
        at: s,
        drawn: 0,
        end: out.length ? out[out.length - 1]!.t : 1,
      };
      crackles++;
    };

    const star = (x: number, y: number, r: number, a: number) => {
      ctx.globalAlpha = Math.min(1, a);
      ctx.drawImage(starSprite(tintBucket(x, y)), x - r, y - r, 2 * r, 2 * r);
      ctx.globalAlpha = 1;
      ctx.strokeStyle = `rgba(255,255,255,${(a * 0.9).toFixed(3)})`;
      ctx.lineWidth = 0.8;
      ctx.beginPath();
      ctx.moveTo(x - r * 1.6, y);
      ctx.lineTo(x + r * 1.6, y);
      ctx.moveTo(x, y - r * 1.6);
      ctx.lineTo(x, y + r * 1.6);
      ctx.stroke();
    };

    loop = createLoop(
      cv,
      (now) => {
        const s = now / 1000;
        if (born < 0) born = s;
        const dt = Math.min(0.05, s - (last || s));
        last = s;
        const age = s - born;
        const k =
          tier === "lite" || Math.min(W, H) < 48
            ? 1
            : Math.min(1, age / GROW_S);
        const ease = 1 - (1 - k) ** 2;
        grow(ease * tMax + 1);

        const quiet = tier === "lite" || Math.min(W, H) < 48;
        let flare: Seg | null = null;
        if (!quiet && k >= 1) {
          if (pulseRef.current !== seen) {
            seen = pulseRef.current;
            asked = crackles < CRACKLES * 4;
          }
          if (
            !crackle &&
            over &&
            (asked || (crackles < CRACKLES && age > nextCrackle))
          ) {
            asked = false;
            startCrackle(s);
          }
          if (crackle) {
            const thr = ((s - crackle.at) / 0.9) * crackle.end;
            while (
              crackle.drawn < crackle.segs.length &&
              crackle.segs[crackle.drawn]!.t <= thr
            )
              stroke((flare = crackle.segs[crackle.drawn++]!));
            if (crackle.drawn >= crackle.segs.length) {
              crackle = null;
              nextCrackle = age + rnd(4, 8);
            }
          }
        }
        if (big && k >= 1 && !crackle && !dirty && ++skip % 2) return;
        if (dirty || k < 1) {
          const st = still.ctx;
          st.clearRect(0, 0, CW, CH);
          st.globalAlpha = ease;
          if (over) st.drawImage(crust.c, 0, 0, CW, CH);
          st.globalAlpha = 1;
          st.drawImage(ice.c, 0, 0, CW, CH);
          if (pad) st.drawImage(rime.c, 0, 0, CW, CH);
          if (!big) {
            bloom.ctx.clearRect(0, 0, bloom.c.width, bloom.c.height);
            bloom.ctx.drawImage(ice.c, 0, 0, bloom.c.width, bloom.c.height);
            if (pad) bloom.ctx.drawImage(rime.c, 0, 0, bloom.c.width, bloom.c.height);
          }
          dirty = false;
        }

        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        ctx.clearRect(0, 0, CW, CH);
        const breath = 0.85 + 0.15 * Math.sin(s * 1.1);
        ctx.globalAlpha = ease * breath;
        if (pad) ctx.drawImage(halo.c, 0, 0, CW, CH);
        ctx.globalAlpha = 1;
        ctx.drawImage(still.c, 0, 0, CW, CH);
        ctx.globalCompositeOperation = "lighter";
        ctx.globalAlpha = 0.55 * breath;
        ctx.imageSmoothingQuality = "low";
        if (!big) ctx.drawImage(bloom.c, 0, 0, CW, CH);

        if (tier === "full" && !big) {
          const sx = sheen.ctx;
          if ((sheenTick = (sheenTick + 1) % 2) === 0) {
            sx.globalCompositeOperation = "source-over";
            sx.clearRect(0, 0, CW, CH);
            sx.drawImage(still.c, 0, 0, CW, CH);
            sx.globalCompositeOperation = "source-in";
            const band = big ? 160 : 45;
            const period = big ? 9 : 5.5;
            const span = Math.max(CW, CH) + 4 * band;
            const at = ((s % period) / period) * span - 2 * band;
            const g = sx.createLinearGradient(at - band, at - band, at + band, at + band);
            g.addColorStop(0, "rgba(100,240,205,0)");
            g.addColorStop(0.32, "rgba(100,240,205,0.4)");
            g.addColorStop(0.5, "rgba(255,255,255,0.9)");
            g.addColorStop(0.68, "rgba(165,135,255,0.4)");
            g.addColorStop(1, "rgba(165,135,255,0)");
            sx.fillStyle = g;
            sx.fillRect(0, 0, CW, CH);
          }
          ctx.globalAlpha = 0.9;
          ctx.drawImage(sheen.c, 0, 0, CW, CH);
        }
        ctx.globalAlpha = 1;
        ctx.globalCompositeOperation = "source-over";

        if (
          !quiet &&
          ease > 0.6 &&
          motes.length < Math.round((big ? 60 : 26) * density) &&
          Math.random() < dt * 14 * density
        ) {
          const u = Math.random() * 2 * (W + H);
          const [x, y, nx, ny] =
            u < W
              ? [pad + u, pad, 0, -1]
              : u < W + H
                ? [pad + W, pad + u - W, 1, 0]
                : u < 2 * W + H
                  ? [pad + 2 * W + H - u, pad + H, 0, 1]
                  : [pad, pad + 2 * (W + H) - u, -1, 0];
          const v = big ? rnd(12, 30) : rnd(4, 12);
          const dir = big ? -1 : 1;
          motes.push({
            x,
            y,
            vx: dir * nx * v + rnd(-3, 3),
            vy: dir * ny * v + (big ? rnd(-4, 4) : -rnd(2, 8)),
            life: 0,
            span: rnd(1.6, 3.4),
            r: rnd(0.5, 1.4),
            p: rnd(0, TAU),
            c: pick().join(","),
          });
        }
        motes = motes.filter((m) => m.life < m.span);
        ctx.globalCompositeOperation = "lighter";
        for (const m of motes) {
          m.life += dt;
          m.x += m.vx * dt;
          m.y += m.vy * dt;
          const fade = Math.sin((Math.PI * m.life) / m.span);
          const tw = 0.55 + 0.45 * Math.sin(s * 9 + m.p);
          ctx.fillStyle = `rgba(${m.c},${(fade * tw * 0.45).toFixed(3)})`;
          ctx.beginPath();
          ctx.arc(m.x, m.y, m.r * 3, 0, TAU);
          ctx.fill();
          ctx.fillStyle = `rgba(255,255,255,${(fade * tw).toFixed(3)})`;
          ctx.fillRect(m.x - m.r / 2, m.y - m.r / 2, m.r, m.r);
        }
        ctx.globalCompositeOperation = "source-over";

        ctx.globalCompositeOperation = "lighter";
        if (flare) star(flare.x1, flare.y1, 9, 0.9);
        for (const t of tips) {
          const flash = Math.max(0, Math.sin(s * t.f + t.p)) ** 10 * ease;
          if (flash > 0.02) star(t.x, t.y, t.r * (0.6 + 0.4 * flash), flash);
        }
        ctx.globalCompositeOperation = "source-over";
        if (quiet && k >= 1) return false;
      },
      () => {
        last = 0;
      },
    );
    return () => {
      loop?.dispose();
      stopSize();
      window.clearTimeout(wait);
      for (const l of [ice, rime, crust, halo, sheen, bloom, still]) {
        l.c.width = 0;
        l.c.height = 0;
      }
    };
  }, [pad, size, over, tier]);

  return (
    <canvas
      ref={ref}
      aria-hidden="true"
      data-fx="frost"
      style={{
        position: "absolute",
        left: -pad,
        top: -pad,
        width: `calc(100% + ${2 * pad}px)`,
        height: `calc(100% + ${2 * pad}px)`,
        pointerEvents: "none",
        zIndex: over ? 2 : -1,
      }}
    />
  );
}
