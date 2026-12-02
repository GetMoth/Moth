import type { Box } from "./draw";
import type { Deco } from "./theme";

/** A small seeded generator, so the preview and the saved image draw the same effect. */
export function seeded(seed: number) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export function seedOf(text: string): number {
  let h = 2166136261;
  for (let i = 0; i < text.length; i++)
    h = Math.imul(h ^ text.charCodeAt(i), 16777619);
  return h >>> 0;
}

type Rand = () => number;
const between = (r: Rand, a: number, b: number) => a + r() * (b - a);

function lamp(ctx: CanvasRenderingContext2D, box: Box, r: Rand) {
  for (let i = 0; i < 46; i++) {
    const x = box.x + r() * box.w;
    const y = box.y + r() * box.h;
    const s = between(r, 0.6, 1.8);
    const c = r() < 0.6 ? "255,208,140" : "231,166,216";
    const g = ctx.createRadialGradient(x, y, 0, x, y, s * 5);
    g.addColorStop(0, `rgba(${c},${between(r, 0.35, 0.8).toFixed(2)})`);
    g.addColorStop(1, `rgba(${c},0)`);
    ctx.fillStyle = g;
    ctx.fillRect(x - s * 5, y - s * 5, s * 10, s * 10);
  }
}

/** Night's own effect, drawn over the mosaic and under the text: warm lamp specks. */
export function drawDeco(ctx: CanvasRenderingContext2D, deco: Deco, box: Box, _radius: number, seed: number) {
  const r = seeded(seed);
  ctx.save();
  if (deco === "lamp") lamp(ctx, box, r);
  ctx.restore();
}
