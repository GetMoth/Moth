import { useEffect, useRef, type ComponentType } from "react";
import { TAU, context2d, createLoop, observeSize, type Loop } from "./loop";
import { TIER_POINTS, canvasDpr, liteSkip, usePerfTier, usePowerSaving } from "./perf";
import { useReducedMotion } from "./useReducedMotion";
import { useGlowRgb } from "./glow";
import { spawn, steer, type Moth } from "./flight";
import { useThemeSpec, type EffectId } from "../themes";
import { ThemeFx } from "./PackEffect";
import { CassetteCard } from "./CassetteCard";

export type MothSwarmProps = {
  n?: number;
  size?: number;
  pad?: number;
  rgb?: string;
  behind?: boolean;
  /** The host is art (a cover, a profile picture) the effect may draw over; other hosts hold text, so it stays behind them. */
  over?: boolean;
  /** The host is the one thing the effect gathers round (a recap number or cover); beans keep clear of its text. */
  rim?: boolean;
  /** Brew: steam rises off the top of the art (Plan's live cover). */
  steam?: boolean;
  /** Changes when the moment changes (a new Rewind slide); an effect may answer it. */
  pulse?: number;
};

/** The glow at full strength, drawn once; each frame stamps it with the moth's flicker as alpha. */
function glowSprite(R: number, rgb: string, dpr: number): HTMLCanvasElement {
  const r = R * 6;
  const cv = document.createElement("canvas");
  cv.width = cv.height = Math.max(2, Math.ceil(2 * r * dpr));
  const c = cv.getContext("2d");
  if (c) {
    c.scale(dpr, dpr);
    const g = c.createRadialGradient(r, r, 0, r, r, r);
    g.addColorStop(0, `rgba(${rgb},0.45)`);
    g.addColorStop(1, `rgba(${rgb},0)`);
    c.fillStyle = g;
    c.beginPath();
    c.arc(r, r, r, 0, TAU);
    c.fill();
  }
  return cv;
}

/** Draws one moth and returns the square it touched, so the next frame clears only that. */
function draw(ctx: CanvasRenderingContext2D, m: Moth, s: number, R: number, sprite: HTMLCanvasElement): number[] {
  const beat = Math.abs(Math.sin(s * m.fl + m.ph));
  const fk = 0.55 + 0.45 * Math.pow(Math.sin(s * 3.1 + m.ph * 2), 2);
  const px = m.x + Math.cos(m.th + 1.57) * beat * 1.2;
  const py = m.y + Math.sin(m.th + 1.57) * beat * 1.2;
  const r = R * 6;
  ctx.globalAlpha = fk;
  ctx.drawImage(sprite, px - r, py - r, 2 * r, 2 * r);
  ctx.globalAlpha = 1;
  ctx.fillStyle = `rgba(255,244,226,${fk.toFixed(3)})`;
  ctx.beginPath();
  ctx.ellipse(px, py, R * (0.6 + 0.6 * beat), R * 0.8, m.th, 0, TAU);
  ctx.fill();
  return [px - r - 1, py - r - 1, 2 * r + 2, 2 * r + 2];
}

function SwarmCanvas({ n = 5, size = 1.5, pad = 24, rgb: own, behind = false, over = false }: MothSwarmProps) {
  const themed = useGlowRgb();
  const rgb = own ?? themed;
  const tier = usePerfTier();
  const ref = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const cv = ref.current;
    const host = cv?.parentElement;
    const ctx = cv ? context2d(cv) : null;
    if (!cv || !host || !ctx) return;
    let dpr = canvasDpr(tier);
    let sprite = glowSprite(size, rgb, dpr);
    let dirty: number[][] = [];
    let W = 0;
    let H = 0;
    let last = performance.now();
    let loop: Loop | null = null;
    let reach = pad;
    const fit = () => {
      const r = host.getBoundingClientRect();
      if (r.width === W && r.height === H) return;
      reach = !over && r.height <= 64 ? Math.min(pad, 14) : pad;
      W = r.width;
      H = r.height;
      const big = W * H > 500_000 ? 1 : canvasDpr(tier);
      if (big !== dpr) {
        dpr = big;
        sprite = glowSprite(size, rgb, dpr);
      }
      dirty = [];
      cv.width = (W + 2 * pad) * dpr;
      cv.height = (H + 2 * pad) * dpr;
      loop?.restart();
    };
    fit();
    const stopSize = observeSize(host, fit);
    const count = Math.max(1, Math.ceil(n * TIER_POINTS[tier]));
    const moths = Array.from({ length: count }, () => spawn(pad, W, H, reach));
    loop = createLoop(
      cv,
      (t) => {
        if (liteSkip(tier, t, last)) return;
        const dt = Math.min(tier === "lite" ? 0.1 : 0.05, (t - last) / 1000);
        last = t;
        const s = t / 1000;
        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        for (const [x, y, w, h] of dirty) ctx.clearRect(x!, y!, w!, h!);
        ctx.globalCompositeOperation = "lighter";
        dirty = moths.map((m) => {
          steer(m, pad, W, H, dt, s, reach);
          return draw(ctx, m, s, size, sprite);
        });
      },
      () => {
        last = performance.now();
      },
    );
    return () => {
      loop?.dispose();
      stopSize();
    };
  }, [n, size, pad, rgb, tier, over]);

  return (
    <canvas
      ref={ref}
      aria-hidden="true"
      style={{
        position: "absolute",
        left: -pad,
        top: -pad,
        width: `calc(100% + ${2 * pad}px)`,
        height: `calc(100% + ${2 * pad}px)`,
        pointerEvents: "none",
        zIndex: behind ? -1 : 0,
      }}
    />
  );
}

const EFFECTS: Record<EffectId, ComponentType<MothSwarmProps>> = { moths: SwarmCanvas };
const DEV_FX = import.meta.env.DEV && typeof location !== "undefined" ? (new URLSearchParams(location.search).get("fx") as EffectId | null) : null;

export function MothSwarm(props: MothSwarmProps) {
  const reduced = useReducedMotion();
  const saving = usePowerSaving();
  const themed = useThemeSpec().effect;
  const id = DEV_FX && Object.hasOwn(EFFECTS, DEV_FX) ? DEV_FX : themed;
  if (id === "cassette") return props.over ? <CassetteCard {...props} still={reduced || saving} /> : reduced || saving ? null : <SwarmCanvas {...props} />;
  const Effect = Object.hasOwn(EFFECTS, id) ? EFFECTS[id] : undefined;
  if (!Effect) return <ThemeFx {...props} slot="card" />;
  if (reduced || saving) return null;
  return <Effect {...props} />;
}
