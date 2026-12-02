import type { Glow } from "../bindings/Glow";

const violet = (alpha: number) => `color-mix(in srgb,var(--cover-glow, var(--c-violet)) ${Math.round(alpha * 100)}%,transparent)`;

export type GlowStyle = { filter: string; ring: string; pool: number };

export function glowStyle(g: Glow): GlowStyle {
  const p = g.pull;
  const ring =
    g.ring === "strong"
      ? `0 0 0 1px ${violet(Math.round(40 + p * 40) / 100)},0 18px 50px -14px ${violet(Math.round(p * 95) / 100)}`
      : g.ring === "soft"
        ? `0 0 0 1px ${violet(0.22)},0 12px 30px -18px ${violet(0.45)}`
        : "0 0 0 1px var(--color-neutral-900)";
  return { filter: `brightness(${g.brightness.toFixed(2)}) saturate(${g.saturate.toFixed(2)})`, ring, pool: g.pool };
}

export const LIVE_RING = "0 0 0 1px color-mix(in srgb,var(--color-accent) 60%,transparent),0 24px 60px -24px color-mix(in srgb,var(--color-accent) 80%,transparent)";
