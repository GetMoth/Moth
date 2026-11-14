import { useEffect, useRef } from "react";
import { TAU, context2d, createLoop, observeSize, type Loop } from "./loop";
import { edgePoint, hostShape, layer, rnd, roundRect, type Layer } from "./cardFx";
import { TIER_POINTS, usePerfTier } from "./perf";
import type { MothSwarmProps } from "./MothSwarm";

type Flake = { x: number; y: number; s: number; a: number; c: number; t: number; o: number };
type Twinkle = { x: number; y: number; p: number; f: number; r: number; c: number };
type Heart = { x: number; y: number; vx: number; vy: number; life: number; span: number; r: number; c: number; p: number; sway: number; spin: number };

const GROW_S = 3;

const CANDY: readonly (readonly [number, number, number])[] = [
  [255, 79, 163],
  [255, 140, 198],
  [214, 31, 105],
  [180, 140, 255],
  [255, 154, 122],
  [255, 210, 122],
  [255, 255, 255],
  [240, 36, 127],
];
const rgba = (c: number, a: number) => {
  const [r, g, b] = CANDY[c]!;
  return `rgba(${r},${g},${b},${a})`;
};
const HEART = 7;

function heartPath(ctx: CanvasRenderingContext2D, r: number) {
  ctx.beginPath();
  ctx.moveTo(0, r * 0.95);
  ctx.bezierCurveTo(-r * 0.15, r * 0.8, -r * 1.05, r * 0.15, -r * 1.05, -r * 0.35);
  ctx.bezierCurveTo(-r * 1.05, -r * 0.95, -r * 0.35, -r * 1.2, 0, -r * 0.6);
  ctx.bezierCurveTo(r * 0.35, -r * 1.2, r * 1.05, -r * 0.95, r * 1.05, -r * 0.35);
  ctx.bezierCurveTo(r * 1.05, r * 0.15, r * 0.15, r * 0.8, 0, r * 0.95);
  ctx.closePath();
}

/** The flat pink heart with a soft pink glow, drawn once at 32px and scaled when used. */
function heartSprite(): HTMLCanvasElement {
  return ((ci) => {
    const S = 64;
    const c = document.createElement("canvas");
    c.width = S;
    c.height = S;
    const g = c.getContext("2d")!;
    g.translate(S / 2, S / 2 + 2);
    heartPath(g, 15);
    g.shadowColor = rgba(ci, 0.95);
    g.shadowBlur = 12;
    g.fillStyle = rgba(ci, 1);
    g.fill();
    g.shadowBlur = 4;
    g.fill();
    return c;
  })(HEART);
}

function sparkle(ctx: CanvasRenderingContext2D, x: number, y: number, r: number, colour: string, a: number) {
  ctx.globalAlpha = a;
  ctx.fillStyle = colour;
  ctx.beginPath();
  ctx.moveTo(x, y - r);
  ctx.quadraticCurveTo(x, y, x + r, y);
  ctx.quadraticCurveTo(x, y, x, y + r);
  ctx.quadraticCurveTo(x, y, x - r, y);
  ctx.quadraticCurveTo(x, y, x, y - r);
  ctx.fill();
  ctx.globalAlpha = a * 0.35;
  ctx.beginPath();
  ctx.arc(x, y, r * 0.9, 0, TAU);
  ctx.fill();
  ctx.globalAlpha = 1;
}

/** The heartbeat: a strong beat and a softer echo every 1.1s. */
const beat = (s: number) => {
  const t = s % 1.1;
  return Math.exp(-(((t - 0.05) / 0.07) ** 2)) + 0.6 * Math.exp(-(((t - 0.3) / 0.08) ** 2));
};

/** Sweetheart's stand-in for the moths: flat glowing hearts that sparkle. Round a cover, a ring of glitter and heart sprinkles sits behind it, a glow beats like a heart and hearts float off its sides; round the whole screen (Rewind, no pad), glitter gathers in from the edges and hearts drift up from the bottom; anywhere else a few hearts float up. */
export function HeartsCanvas({ n = 9, pad = 44, size = 1.6, over = false, behind = false, pulse = 0 }: MothSwarmProps) {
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
    const sprite = heartSprite();
    const screen = over && pad === 0;
    let dpr = screenDpr;
    let big = false;
    let W = 0;
    let H = 0;
    let X = 0;
    let Y = 0;
    let R = 0;
    let CW = 0;
    let CH = 0;
    let wait = 0;
    let flakes: Flake[] = [];
    let twinkles: Twinkle[] = [];
    let hearts: Heart[] = [];
    let drawn = 0;
    let capped = Infinity;
    let roundHost = false;
    let seen = pulseRef.current;
    let born = -1;
    let last = 0;
    let glitter: Layer = layer(1, 1, dpr);
    let halo: Layer = layer(1, 1, dpr);
    let bloom: Layer = layer(1, 1, 1);
    let dirty = true;
    let loop: Loop | null = null;

    /** A point on the host's edge at distance u round it, with the inward normal; a round host (the profile picture) uses its circle. */
    const rim = (u: number): [number, number, number, number] => {
      if (!roundHost) return edgePoint(u, pad, W, H);
      const a = (u / (2 * (W + H))) * TAU;
      return [pad + W / 2 + (Math.cos(a) * W) / 2, pad + H / 2 + (Math.sin(a) * H) / 2, -Math.cos(a), -Math.sin(a)];
    };

    const build = () => {
      CW = W + 2 * pad;
      CH = H + 2 * pad;
      flakes = [];
      twinkles = [];
      hearts = [];
      drawn = 0;
      roundHost = R >= Math.min(W, H) * 0.45 && Math.abs(W - H) < 0.1 * Math.max(W, H);
      const ringed = over && (pad >= 8 || screen);
      glitter = layer(ringed ? CW : 1, ringed ? CH : 1, dpr);
      bloom = ringed && !big && tier === "full" ? layer(CW / 5, CH / 5, 1) : layer(1, 1, 1);
      dirty = true;

      if (ringed) {
        const cap = parseFloat(getComputedStyle(host).getPropertyValue("--hearts-reach")) || Infinity;
        capped = cap;
        const reach = screen ? Math.min(Math.min(W, H) * 0.13, 120) : Math.min(cap, pad * 0.85, Math.max(8, Math.min(W, H) * 0.2));
        const side = screen ? 1 : -1;
        const count = Math.round(((2 * (W + H)) / (screen ? 0.7 : 0.5)) * density);
        for (let i = 0; i < count; i++) {
          const [ex, ey, nx, ny] = rim(Math.random() * 2 * (W + H));
          const d = 2 + reach * Math.random() ** 1.8;
          const c = Math.random() < 0.18 ? 6 : Math.random() < 0.12 ? 5 : Math.floor(Math.random() * 5);
          flakes.push({ x: ex + side * nx * d, y: ey + side * ny * d, s: rnd(0.9, 2.6) * (1 - 0.5 * (d / reach)), a: rnd(0, TAU), c, t: d / reach, o: rnd(0.5, 0.95) * (1 - 0.6 * (d / reach)) });
        }
        if (!roundHost)
          for (const [cx, cy, ax, ay] of [[pad, pad, -1, -1], [pad + W, pad, 1, -1], [pad + W, pad + H, 1, 1], [pad, pad + H, -1, 1]] as const)
            for (let i = 0; i < Math.round((screen ? 120 : 70) * density); i++) {
              const d = 3 + reach * (screen ? 1.8 : 1.1) * Math.random() ** 1.5;
              const a = Math.atan2(ay, ax) + (screen ? Math.PI : 0) + rnd(-0.75, 0.75);
              flakes.push({ x: cx + Math.cos(a) * d, y: cy + Math.sin(a) * d, s: rnd(0.8, 2.2), a: rnd(0, TAU), c: Math.floor(Math.random() * 7), t: d / (reach * 1.8), o: rnd(0.45, 0.9) });
            }
        for (let i = 0; i < Math.round(((2 * (W + H)) / (screen ? 34 : 30)) * density); i++) {
          const [ex, ey, nx, ny] = rim(Math.random() * 2 * (W + H));
          const d = 6 + reach * 0.7 * Math.random() ** 1.5;
          flakes.push({ x: ex + side * nx * d, y: ey + side * ny * d, s: rnd(2.6, 5) * (screen ? 1.5 : 1), a: rnd(-0.5, 0.5), c: -1, t: d / reach, o: rnd(0.85, 1) });
        }
        if (screen) {
          const g = glitter.ctx;
          const glow = g.createRadialGradient(pad + W / 2, pad + H / 2, Math.min(W, H) * 0.35, pad + W / 2, pad + H / 2, Math.hypot(W, H) * 0.56);
          glow.addColorStop(0, "rgba(240,36,127,0)");
          glow.addColorStop(0.7, "rgba(240,36,127,0.08)");
          glow.addColorStop(1, "rgba(240,36,127,0.32)");
          g.fillStyle = glow;
          g.fillRect(pad, pad, W, H);
        }
        flakes.sort((p, q) => p.t - q.t);
        for (let i = 0; i < Math.round((screen ? 160 : 110) * density); i++) {
          const f = flakes[Math.floor(Math.random() * flakes.length)];
          if (f && f.c >= 0) twinkles.push({ x: f.x, y: f.y, p: rnd(0, TAU), f: rnd(0.6, 1.8), r: rnd(2.5, 5.5), c: f.c === 2 ? 6 : f.c });
        }
      }

      halo = pad && over ? layer(CW, CH, dpr) : layer(1, 1, 1);
      const h = halo.ctx;
      for (const [blur, col] of pad && over
        ? ([
            [pad * 0.9, "214,31,105,0.85"],
            [pad * 0.5, "180,140,255,0.5"],
            [pad * 0.25, "255,140,198,0.95"],
          ] as const)
        : []) {
        h.shadowColor = `rgba(${col})`;
        h.shadowBlur = blur;
        h.strokeStyle = "rgba(255,150,200,0.7)";
        h.lineWidth = 3;
        roundRect(h, pad, pad, W, H, R);
        h.stroke();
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

    const grow = (thr: number) => {
      const g = glitter.ctx;
      while (drawn < flakes.length && flakes[drawn]!.t <= thr) {
        const f = flakes[drawn++]!;
        g.save();
        g.translate(f.x, f.y);
        g.rotate(f.a);
        g.globalAlpha = f.o;
        if (f.c < 0) g.drawImage(sprite, -f.s * 2, -f.s * 2, f.s * 4, f.s * 4);
        else {
          g.fillStyle = rgba(f.c, 1);
          if (f.c === 5 || f.c === 6) {
            g.beginPath();
            for (let k = 0; k < 6; k++) g.lineTo(Math.cos((k * TAU) / 6) * f.s, Math.sin((k * TAU) / 6) * f.s);
            g.fill();
          } else g.fillRect(-f.s, -f.s * 0.6, f.s * 2, f.s * 1.2);
        }
        g.restore();
        dirty = true;
      }
    };

    const spawnHeart = (anywhere = false) => {
      if (screen) {
        const y0 = anywhere ? pad + H * rnd(0.2, 1) : pad + H + 10;
        const vy = rnd(18, 42);
        const edge = W < 600 ? 0.045 : 0.06;
        const lane = Math.random() < 0.5 ? rnd(0, edge) : rnd(1 - edge, 1);
        hearts.push({ x: pad + lane * W, y: y0, vx: rnd(-3, 3), vy: -vy, life: 0, span: (y0 - pad + 20) / vy, r: rnd(6, 15), c: HEART, p: rnd(0, TAU), sway: rnd(4, 12), spin: rnd(0.7, 1.6) });
        return;
      }
      const [ex, ey, nx, ny] = rim(over ? Math.random() * 2 * (W + H) : W + Math.random() * (W + 2 * H));
      const off = -rnd(0, Math.min(pad * 0.5, 14));
      const low = !over && H <= 64;
      hearts.push({ x: ex + nx * off, y: ey + ny * off, vx: rnd(-4, 4), vy: -(low ? rnd(5, 11) : rnd(10, 26)), life: 0, span: low ? rnd(1.2, 2) : rnd(1.8, 3.4), r: rnd(3.5, 8.5) * (over ? Math.min(1, capped / 20) : 1.8), c: HEART, p: rnd(0, TAU), sway: rnd(3, 8), spin: rnd(0.7, 1.6) });
    };

    loop = createLoop(
      cv,
      (now) => {
        const s = now / 1000;
        if (born < 0) born = s;
        const dt = Math.min(0.05, s - (last || s));
        last = s;
        const age = s - born;
        const quiet = tier === "lite" || Math.min(W, H) < 48;
        const k = quiet ? 1 : Math.min(1, age / GROW_S);
        const ease = 1 - (1 - k) ** 2;
        if (over) grow(ease * (flakes.length ? flakes[flakes.length - 1]!.t : 1) + 0.001);

        if (over && dirty && bloom.c.width > 1) {
          bloom.ctx.clearRect(0, 0, bloom.c.width, bloom.c.height);
          bloom.ctx.drawImage(glitter.c, 0, 0, bloom.c.width, bloom.c.height);
        }
        dirty = false;

        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        ctx.clearRect(0, 0, CW, CH);
        const b = beat(s);
        if (pad && over) {
          ctx.globalAlpha = ease * (0.45 + 0.55 * Math.min(1, b));
          ctx.drawImage(halo.c, 0, 0, CW, CH);
        }
        ctx.globalAlpha = 1;
        if (over) {
          if (bloom.c.width > 1) {
            ctx.globalAlpha = 0.35 + 0.15 * Math.min(1, b);
            ctx.drawImage(bloom.c, 0, 0, CW, CH);
            ctx.globalAlpha = 1;
          }
          ctx.drawImage(glitter.c, 0, 0, CW, CH);
        }

        for (const t of twinkles) {
          const flash = Math.max(0, Math.sin(s * t.f * 2.2 + t.p)) ** 12 * ease;
          if (flash > 0.03) sparkle(ctx, t.x, t.y, t.r * (0.5 + 0.5 * flash), rgba(t.c, 1), flash);
        }

        if (!quiet && ease > 0.5) {
          const want = Math.round((screen ? 34 : big ? 40 : over ? 26 : Math.max(4, n * 0.6)) * density);
          if (screen && hearts.length === 0) for (let i = 0; i < want * 0.6; i++) spawnHeart(true);
          if (hearts.length < want && Math.random() < dt * (screen ? 10 : over ? 11 : 3) * density) spawnHeart();
          if (pulseRef.current !== seen) {
            seen = pulseRef.current;
            if (screen) for (let i = 0; i < 8; i++) spawnHeart();
          }
        }

        hearts = hearts.filter((h) => h.life < h.span);
        for (const h of hearts) {
          h.life += dt;
          h.x += (h.vx + Math.sin(s * 1.6 + h.p) * h.sway) * dt;
          h.y += h.vy * dt;
          const q = h.life / h.span;
          const fade = Math.sin(Math.PI * Math.min(1, q)) ** 0.8;
          const r = h.r * (0.92 + 0.08 * Math.min(1, b));
          ctx.globalAlpha = Math.max(0, fade);
          ctx.save();
          ctx.translate(h.x, h.y);
          ctx.rotate(Math.sin(s * h.spin + h.p) * 0.18);
          ctx.drawImage(sprite, -r * 2, -r * 2, r * 4, r * 4);
          ctx.restore();
          const flash = Math.max(0, Math.sin(s * 1.9 * h.spin + h.p * 3)) ** 16 * fade;
          if (flash > 0.04) sparkle(ctx, h.x + r * 0.75, h.y - r * 0.7, r * 0.75, "#ffffff", flash);
        }
        ctx.globalAlpha = 1;

        if (quiet && k >= 1) {
          if (screen) return false;
          const sz = Math.max(12, Math.min(18, Math.min(W, H) * 0.5));
          const count = Math.min(W, H) < 16 ? 1 : 3;
          for (let i = 0; i < count; i++) {
            const [ex, ey] = count === 1 ? [pad + W, pad] : rim((i / 3 + 0.12) * 2 * (W + H));
            ctx.drawImage(sprite, ex - sz / 2, ey - sz / 2, sz, sz);
          }
          return false;
        }
      },
      () => {
        last = 0;
      },
    );
    return () => {
      loop?.dispose();
      stopSize();
      window.clearTimeout(wait);
      for (const l of [glitter, halo, bloom]) {
        l.c.width = 0;
        l.c.height = 0;
      }
    };
  }, [n, pad, size, over, tier]);

  return (
    <canvas
      ref={ref}
      aria-hidden="true"
      data-fx="hearts"
      style={{ position: "absolute", left: -pad, top: -pad, width: `calc(100% + ${2 * pad}px)`, height: `calc(100% + ${2 * pad}px)`, pointerEvents: "none", zIndex: behind ? -1 : 0 }}
    />
  );
}
