import { roundedRect, type Box } from "./draw";
import type { Deco } from "./theme";

const TAU = Math.PI * 2;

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
  for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 16777619);
  return h >>> 0;
}

type Rand = () => number;
const between = (r: Rand, a: number, b: number) => a + r() * (b - a);

/** A point on the box's edge at distance u along its perimeter, with the inward normal. */
function edge(box: Box, u: number): [number, number, number, number] {
  const { x, y, w, h } = box;
  const p = ((u % (2 * (w + h))) + 2 * (w + h)) % (2 * (w + h));
  if (p < w) return [x + p, y, 0, 1];
  if (p < w + h) return [x + w, y + p - w, -1, 0];
  if (p < 2 * w + h) return [x + 2 * w + h - p, y + h, 0, -1];
  return [x, y + 2 * (w + h) - p, 1, 0];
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
  ctx.globalAlpha = 1;
}

function heart(ctx: CanvasRenderingContext2D, x: number, y: number, r: number, turn: number) {
  ctx.save();
  ctx.translate(x, y);
  ctx.rotate(turn);
  ctx.beginPath();
  ctx.moveTo(0, r * 0.95);
  ctx.bezierCurveTo(-r * 0.15, r * 0.8, -r * 1.05, r * 0.15, -r * 1.05, -r * 0.35);
  ctx.bezierCurveTo(-r * 1.05, -r * 0.95, -r * 0.35, -r * 1.2, 0, -r * 0.6);
  ctx.bezierCurveTo(r * 0.35, -r * 1.2, r * 1.05, -r * 0.95, r * 1.05, -r * 0.35);
  ctx.bezierCurveTo(r * 1.05, r * 0.15, r * 0.15, r * 0.8, 0, r * 0.95);
  ctx.closePath();
  ctx.shadowColor = "rgba(240,36,127,0.9)";
  ctx.shadowBlur = r * 0.9;
  ctx.fillStyle = "#f0247f";
  ctx.fill();
  ctx.restore();
}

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

function horizon(ctx: CanvasRenderingContext2D, box: Box, r: Rand) {
  for (let i = 0; i < 140; i++) {
    const red = r() < 0.06;
    ctx.globalAlpha = between(r, 0.25, 0.85);
    ctx.fillStyle = red ? "#d61f3a" : r() < 0.5 ? "#f2f2f6" : "#8a8a94";
    ctx.beginPath();
    ctx.arc(box.x + r() * box.w, box.y + r() * box.h, red ? 1.2 : between(r, 0.3, 0.9), 0, TAU);
    ctx.fill();
  }
  ctx.globalAlpha = 1;
  ctx.strokeStyle = "rgba(242,242,246,0.7)";
  ctx.lineWidth = 1;
  const t = 10;
  for (const [x, y, sx, sy] of [[box.x + 6, box.y + 6, 1, 1], [box.x + box.w - 6, box.y + 6, -1, 1], [box.x + box.w - 6, box.y + box.h - 6, -1, -1], [box.x + 6, box.y + box.h - 6, 1, -1]] as const) {
    ctx.beginPath();
    ctx.moveTo(x, y + sy * t);
    ctx.lineTo(x, y);
    ctx.lineTo(x + sx * t, y);
    ctx.stroke();
  }
}

function fern(ctx: CanvasRenderingContext2D, r: Rand, x: number, y: number, a: number, len: number, w: number, level: number) {
  let px = x;
  let py = y;
  let ang = a;
  const step = 2.4;
  let next = between(r, 3, 6);
  for (let d = 0; d < len; d += step) {
    ang += between(r, -0.14, 0.14);
    const nx = px + Math.cos(ang) * step;
    const ny = py + Math.sin(ang) * step;
    ctx.lineWidth = w * (1 - d / len) + 0.3;
    ctx.beginPath();
    ctx.moveTo(px, py);
    ctx.lineTo(nx, ny);
    ctx.stroke();
    px = nx;
    py = ny;
    if (level < 2 && d / step > next) {
      next += between(r, 3, 6) * (1 + level * 0.5);
      const left = (len - d) * between(r, 0.32, 0.55);
      fern(ctx, r, px, py, ang + Math.PI / 3, left, w * 0.7, level + 1);
      fern(ctx, r, px, py, ang - Math.PI / 3, left, w * 0.7, level + 1);
    }
  }
}

function frost(ctx: CanvasRenderingContext2D, box: Box, r: Rand, radius: number) {
  ctx.save();
  roundedRect(ctx, box, radius);
  ctx.clip();
  const reach = Math.min(box.w, box.h) * 0.11;
  ctx.lineCap = "round";
  for (const [core, glow] of [["rgba(255,255,255,0.95)", "rgba(40,120,220,0.9)"]] as const) {
    ctx.strokeStyle = core;
    ctx.shadowColor = glow;
    ctx.shadowBlur = 6;
    const seeds = Math.round((2 * (box.w + box.h)) / 22);
    for (let i = 0; i < seeds; i++) {
      const [x, y, nx, ny] = edge(box, r() * 2 * (box.w + box.h));
      if (ny < 0) continue;
      fern(ctx, r, x, y, Math.atan2(ny, nx) + between(r, -0.5, 0.5), reach * (0.3 + r() ** 2 * 1.1), between(r, 1, 1.6), 0);
    }
    for (const [x, y, a] of [[box.x, box.y, Math.PI / 4], [box.x + box.w, box.y, (3 * Math.PI) / 4], [box.x + box.w, box.y + box.h, (-3 * Math.PI) / 4], [box.x, box.y + box.h, -Math.PI / 4]] as const)
      for (let j = 0; j < 4; j++) fern(ctx, r, x, y, a + between(r, -0.6, 0.6), reach * between(r, 0.8, 1.7), 1.6, 0);
  }
  ctx.shadowBlur = 0;
  for (let i = 0; i < 14; i++) {
    const [x, y, nx, ny] = edge(box, r() * 2 * (box.w + box.h));
    const d = r() * reach;
    sparkle(ctx, x + nx * d, y + ny * d, between(r, 3, 6), r() < 0.5 ? "#ffffff" : "#7fd8f0", 0.9);
  }
  ctx.restore();
}

const CANDY = ["#ff4fa3", "#ff8cc6", "#d61f69", "#b48cff", "#ff9a7a", "#ffd27a", "#ffffff"];

function hearts(ctx: CanvasRenderingContext2D, box: Box, r: Rand, radius: number) {
  ctx.save();
  roundedRect(ctx, box, radius);
  ctx.clip();
  const band = 7;
  for (let i = 0; i < Math.round((2 * (box.w + box.h)) / 0.9); i++) {
    const [x, y, nx, ny] = edge(box, r() * 2 * (box.w + box.h));
    if (ny < 0) continue;
    const d = band * -Math.log(1 - r() * 0.98) * 0.5;
    ctx.globalAlpha = between(r, 0.5, 1) * Math.max(0.2, 1 - d / (band * 2.2));
    ctx.fillStyle = CANDY[Math.floor(r() * CANDY.length)]!;
    const s = between(r, 0.7, 2);
    ctx.fillRect(x + nx * d - s, y + ny * d - s * 0.6, s * 2, s * 1.2);
  }
  ctx.globalAlpha = 1;
  for (let i = 0; i < Math.round((2 * (box.w + box.h)) / 34); i++) {
    const [x, y, nx, ny] = edge(box, r() * (box.w + box.h));
    const d = between(r, 2, 7);
    heart(ctx, x + nx * d, y + ny * d, between(r, 3, 6), between(r, -0.5, 0.5));
  }
  for (const [x, y] of [[box.x + box.w - 14, box.y + 16], [box.x + box.w - 30, box.y + 12], [box.x + box.w - 12, box.y + 38]] as const) {
    heart(ctx, x, y, between(r, 8, 11), between(r, -0.4, 0.4));
  }
  for (let i = 0; i < 18; i++) {
    const [x, y, nx, ny] = edge(box, r() * 2 * (box.w + box.h));
    const d = r() * 12;
    sparkle(ctx, x + nx * d, y + ny * d, between(r, 2.5, 5.5), r() < 0.5 ? "#ffd27a" : "#ffffff", 0.95);
  }
  ctx.restore();
}

const BULBS = ["#ff3b4e", "#ffc43d", "#3fd17a", "#4aa3ff", "#fff4d6"];
const BAUBLES = ["#c4223a", "#e8b54a", "#2f7d55", "#d9344c"];
const WIRE = "#1f4a33";
const GOLD = "#e8b54a";

function bulb(ctx: CanvasRenderingContext2D, at: number, down: number, colour: string) {
  const x = 0;
  const y = 0;
  ctx.save();
  ctx.translate(at, down + 1);
  ctx.scale(1.25, 1.25);
  const halo = ctx.createRadialGradient(x, y + 5, 0, x, y + 5, 9);
  halo.addColorStop(0, colour);
  halo.addColorStop(1, "rgba(0,0,0,0)");
  ctx.globalAlpha = 0.4;
  ctx.fillStyle = halo;
  ctx.fillRect(x - 9, y - 4, 18, 18);
  ctx.globalAlpha = 1;
  ctx.fillStyle = "#17382a";
  ctx.fillRect(x - 1.3, y, 2.6, 2.6);
  ctx.fillStyle = colour;
  ctx.beginPath();
  ctx.ellipse(x, y + 5.6, 2.4, 3.5, 0, 0, TAU);
  ctx.fill();
  ctx.globalAlpha = 0.85;
  ctx.fillStyle = "#ffffff";
  ctx.beginPath();
  ctx.ellipse(x, y + 5.4, 0.9, 1.9, 0, 0, TAU);
  ctx.fill();
  ctx.globalAlpha = 1;
  ctx.restore();
}

function bauble(ctx: CanvasRenderingContext2D, x: number, y: number, rad: number, colour: string) {
  ctx.strokeStyle = GOLD;
  ctx.lineWidth = 0.8;
  ctx.beginPath();
  ctx.moveTo(x, y - rad * 1.7);
  ctx.lineTo(x, y - rad * 0.8);
  ctx.stroke();
  ctx.fillStyle = GOLD;
  ctx.fillRect(x - rad * 0.35, y - rad * 1.05, rad * 0.7, rad * 0.35);
  ctx.fillStyle = colour;
  ctx.beginPath();
  ctx.arc(x, y, rad, 0, TAU);
  ctx.fill();
  ctx.globalAlpha = 0.7;
  ctx.fillStyle = "#ffffff";
  ctx.beginPath();
  ctx.arc(x - rad * 0.35, y - rad * 0.35, rad * 0.25, 0, TAU);
  ctx.fill();
  ctx.globalAlpha = 1;
}

function star(ctx: CanvasRenderingContext2D, x: number, y: number, rad: number) {
  ctx.fillStyle = "#f5d88e";
  ctx.shadowColor = "rgba(232,181,74,0.9)";
  ctx.shadowBlur = rad;
  ctx.beginPath();
  for (let i = 0; i < 10; i++) {
    const a = -Math.PI / 2 + (i * Math.PI) / 5;
    const d = i % 2 ? rad * 0.45 : rad;
    ctx.lineTo(x + Math.cos(a) * d, y + Math.sin(a) * d);
  }
  ctx.closePath();
  ctx.fill();
  ctx.shadowBlur = 0;
}

function holly(ctx: CanvasRenderingContext2D, x: number, y: number, flip: number) {
  ctx.save();
  ctx.translate(x, y);
  ctx.scale(flip, 1);
  for (const [turn, len] of [[0.35, 15], [0.95, 14], [1.55, 12]] as const) {
    ctx.save();
    ctx.rotate(turn);
    ctx.beginPath();
    ctx.moveTo(0, 0);
    ctx.quadraticCurveTo(len * 0.25, -len * 0.3, len * 0.5, -len * 0.18);
    ctx.quadraticCurveTo(len * 0.7, -len * 0.4, len, 0);
    ctx.quadraticCurveTo(len * 0.7, len * 0.4, len * 0.5, len * 0.18);
    ctx.quadraticCurveTo(len * 0.25, len * 0.3, 0, 0);
    ctx.fillStyle = "#2f7d55";
    ctx.fill();
    ctx.strokeStyle = "#6fd197";
    ctx.lineWidth = 0.6;
    ctx.beginPath();
    ctx.moveTo(0, 0);
    ctx.lineTo(len * 0.9, 0);
    ctx.stroke();
    ctx.restore();
  }
  for (const [bx, by] of [[-1.6, 0.4], [1.8, -0.8], [0.6, 2.2]] as const) {
    ctx.fillStyle = "#d9344c";
    ctx.beginPath();
    ctx.arc(bx, by, 2.1, 0, TAU);
    ctx.fill();
    ctx.fillStyle = "rgba(255,255,255,0.7)";
    ctx.beginPath();
    ctx.arc(bx - 0.6, by - 0.6, 0.6, 0, TAU);
    ctx.fill();
  }
  ctx.restore();
}

function garland(ctx: CanvasRenderingContext2D, box: Box, r: Rand, radius: number) {
  ctx.save();
  roundedRect(ctx, box, radius);
  ctx.clip();
  for (let i = 0; i < 34; i++) {
    ctx.globalAlpha = between(r, 0.14, 0.45);
    ctx.fillStyle = "#c9dbe6";
    ctx.beginPath();
    ctx.arc(box.x + r() * box.w, box.y + r() * box.h, between(r, 0.6, 1.6), 0, TAU);
    ctx.fill();
  }
  ctx.globalAlpha = 1;
  ctx.strokeStyle = GOLD;
  for (const [inset, width, alpha] of [[5, 1, 0.9], [8.5, 0.6, 0.55]] as const) {
    ctx.globalAlpha = alpha;
    ctx.lineWidth = width;
    roundedRect(ctx, { x: box.x + inset, y: box.y + inset, w: box.w - inset * 2, h: box.h - inset * 2 }, Math.max(0, radius - inset));
    ctx.stroke();
  }
  ctx.globalAlpha = 1;
  const swags = Math.max(2, Math.round(box.w / 100));
  const sag = 11;
  const ends = box.y + 15;
  const posts = box.y + 6;
  const starAt = Math.floor(swags / 2);
  let n = 0;
  ctx.lineCap = "round";
  for (let i = 0; i < swags; i++) {
    const x0 = box.x + 10 + ((box.w - 20) * i) / swags;
    const x1 = box.x + 10 + ((box.w - 20) * (i + 1)) / swags;
    const y0 = i === 0 ? ends : posts;
    const y1 = i === swags - 1 ? ends : posts;
    const cx = (x0 + x1) / 2;
    const cy = (y0 + y1) / 2 + sag * 2;
    ctx.beginPath();
    ctx.moveTo(x0, y0);
    ctx.quadraticCurveTo(cx, cy, x1, y1);
    for (const [colour, width, dash] of [[WIRE, 3.4, []], ["#2f7d55", 2, [1.2, 1.6]], ["#6fd197", 0.7, [0.8, 3]]] as const) {
      ctx.strokeStyle = colour;
      ctx.lineWidth = width;
      ctx.setLineDash([...dash]);
      ctx.stroke();
    }
    ctx.setLineDash([]);
    const at = (t: number): [number, number] => [(1 - t) * (1 - t) * x0 + 2 * (1 - t) * t * cx + t * t * x1, (1 - t) * (1 - t) * y0 + 2 * (1 - t) * t * cy + t * t * y1];
    for (const t of [0.12, 0.31, 0.69, 0.88]) {
      const [x, y] = at(t);
      bulb(ctx, x, y, BULBS[n++ % BULBS.length]!);
    }
    const [lx, ly] = at(0.5);
    if (i === starAt) star(ctx, lx, ly + 11, 6.5);
    else if (r() < 0.85) bauble(ctx, lx, ly + 10, between(r, 3.8, 5), BAUBLES[Math.floor(r() * BAUBLES.length)]!);
  }
  holly(ctx, box.x + 8, box.y + 19, 1);
  holly(ctx, box.x + box.w - 8, box.y + 19, -1);
  ctx.restore();
}

/** Void's event horizon: a red ring tilted round the big number, drawn just under it. */
export function drawHorizonRing(ctx: CanvasRenderingContext2D, around: Box) {
  const cx = around.x + around.w / 2;
  const cy = around.y + around.h * 0.55;
  const rx = around.w * 0.6 + 14;
  ctx.save();
  ctx.translate(cx, cy);
  ctx.rotate(-0.21);
  ctx.scale(1, 0.24);
  ctx.shadowColor = "rgba(214,31,58,0.9)";
  ctx.shadowBlur = 16;
  ctx.strokeStyle = "rgba(214,31,58,0.85)";
  ctx.lineWidth = 6;
  ctx.beginPath();
  ctx.arc(0, 0, rx, 0, TAU);
  ctx.stroke();
  ctx.shadowBlur = 0;
  ctx.strokeStyle = "rgba(255,240,242,0.8)";
  ctx.lineWidth = 1.5;
  ctx.stroke();
  ctx.restore();
}

/** The card's own effect, drawn over the mosaic and under the text: warm lamp specks, a star field with a red horizon, frost from the edges, a glitter border with hearts, or a Christmas card frame with a fairy-light garland. */
export function drawDeco(ctx: CanvasRenderingContext2D, deco: Deco, box: Box, radius: number, seed: number) {
  const r = seeded(seed);
  ctx.save();
  if (deco === "lamp") lamp(ctx, box, r);
  else if (deco === "horizon") horizon(ctx, box, r);
  else if (deco === "frost") frost(ctx, box, r, radius);
  else if (deco === "garland") garland(ctx, box, r, radius);
  else hearts(ctx, box, r, radius);
  ctx.restore();
}
