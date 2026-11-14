import { radiusPx } from "./horizonMath";

export const rnd = (a: number, b: number) => a + Math.random() * (b - a);

export function roundRect(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.arcTo(x + w, y, x + w, y + h, r);
  ctx.arcTo(x + w, y + h, x, y + h, r);
  ctx.arcTo(x, y + h, x, y, r);
  ctx.arcTo(x, y, x + w, y, r);
  ctx.closePath();
}

export type Layer = { c: HTMLCanvasElement; ctx: CanvasRenderingContext2D };

export function layer(w: number, h: number, dpr: number): Layer {
  const c = document.createElement("canvas");
  c.width = Math.max(1, Math.round(w * dpr));
  c.height = Math.max(1, Math.round(h * dpr));
  const ctx = c.getContext("2d")!;
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  return { c, ctx };
}

/** The box a card effect should hug: the host when it is rounded, else its first rounded child at least three quarters of its width, else the host. */
export function hostShape(host: HTMLElement) {
  const hw = host.offsetWidth;
  const hh = host.offsetHeight;
  for (const el of [host, ...Array.from(host.children)]) {
    if (!(el instanceof HTMLElement) || el.tagName === "CANVAS" || el.offsetWidth < hw * 0.75) continue;
    const w = el.offsetWidth;
    const h = el.offsetHeight;
    const r = radiusPx(getComputedStyle(el).borderTopLeftRadius, w, h);
    if (r <= 0) continue;
    const inner = el !== host;
    return { x: inner ? el.offsetLeft : 0, y: inner ? el.offsetTop : 0, w, h, r: Math.min(r, w / 2, h / 2) };
  }
  return { x: 0, y: 0, w: hw, h: hh, r: 0 };
}

/** A point on the card's edge at distance u along its perimeter, with the inward normal. */
export function edgePoint(u: number, pad: number, W: number, H: number): [number, number, number, number] {
  const p = ((u % (2 * (W + H))) + 2 * (W + H)) % (2 * (W + H));
  if (p < W) return [pad + p, pad, 0, 1];
  if (p < W + H) return [pad + W, pad + p - W, -1, 0];
  if (p < 2 * W + H) return [pad + 2 * W + H - p, pad + H, 0, -1];
  return [pad, pad + 2 * (W + H) - p, 1, 0];
}
