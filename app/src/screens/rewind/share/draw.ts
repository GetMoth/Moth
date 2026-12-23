import type { Picture } from "./covers";
import { SHAPE_SPECS, type Shape, type Stop } from "./theme";

export type Box = { x: number; y: number; w: number; h: number };

export const FONT_HEAD = 'Unbounded, "Onest Variable", "Noto Sans JP Variable", "Noto Sans KR Variable", "Noto Sans SC Variable", "Noto Sans Arabic Variable", "Noto Sans Hebrew Variable"';
const WORLD = '"Noto Sans JP Variable", "Noto Sans KR Variable", "Noto Sans SC Variable", "Noto Sans Arabic Variable", "Noto Sans Hebrew Variable"';
/** The body face. Vietnamese sets whole words in Onest: Instrument Sans lacks 47 of its letters, which would otherwise swap face mid-word. */
export function fontBody(): string {
  const vi = typeof document !== "undefined" && document.documentElement.lang.toLowerCase().startsWith("vi");
  return (vi ? '"Onest Variable", "Instrument Sans", ' : '"Instrument Sans", "Onest Variable", ') + WORLD;
}
export const FONT_MONO = '"Geist Mono", "Onest Variable", "Noto Sans JP Variable", "Noto Sans KR Variable", "Noto Sans SC Variable", "Noto Sans Arabic Variable", "Noto Sans Hebrew Variable"';

export function roundedRect(ctx: CanvasRenderingContext2D, { x, y, w, h }: Box, r: number) {
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.arcTo(x + w, y, x + w, y + h, r);
  ctx.arcTo(x + w, y + h, x, y + h, r);
  ctx.arcTo(x, y + h, x, y, r);
  ctx.arcTo(x, y, x + w, y, r);
  ctx.closePath();
}

/** The two end points of a CSS `linear-gradient(<deg>, ...)` over a box. */
export function gradientLine({ x, y, w, h }: Box, deg: number): [number, number, number, number] {
  const a = (deg * Math.PI) / 180;
  const dx = Math.sin(a);
  const dy = -Math.cos(a);
  const half = (Math.abs(w * dx) + Math.abs(h * dy)) / 2;
  const cx = x + w / 2;
  const cy = y + h / 2;
  return [cx - dx * half, cy - dy * half, cx + dx * half, cy + dy * half];
}

export function linear(ctx: CanvasRenderingContext2D, box: Box, deg: number, stops: readonly Stop[]): CanvasGradient {
  const g = ctx.createLinearGradient(...gradientLine(box, deg));
  stops.forEach(([c, at]) => g.addColorStop(at, c));
  return g;
}

/** CSS `radial-gradient(rx ry at px py, colour, transparent 60%)` over a box. */
export function glow(ctx: CanvasRenderingContext2D, box: Box, at: [number, number], radius: [number, number], colour: string) {
  ctx.save();
  ctx.translate(box.x + box.w * at[0], box.y + box.h * at[1]);
  ctx.scale(box.w * radius[0], box.h * radius[1]);
  const g = ctx.createRadialGradient(0, 0, 0, 0, 0, 1);
  g.addColorStop(0, colour);
  g.addColorStop(0.6, "rgba(0,0,0,0)");
  ctx.fillStyle = g;
  ctx.fillRect(-1, -1, 2, 2);
  ctx.restore();
}

/** Draws a picture like `background-size: cover`, centred. */
export function drawCover(ctx: CanvasRenderingContext2D, pic: Picture, { x, y, w, h }: Box) {
  const k = Math.max(w / pic.width, h / pic.height);
  const sw = w / k;
  const sh = h / k;
  ctx.drawImage(pic.source, (pic.width - sw) / 2, (pic.height - sh) / 2, sw, sh, x, y, w, h);
}

const ELLIPSIS = "\u2026";

const fits = (ctx: CanvasRenderingContext2D, text: string, width: number) => ctx.measureText(text).width <= width;

/** One line cut by code point, with an ellipsis, so it is never wider than `width`. */
export function fitText(ctx: CanvasRenderingContext2D, text: string, width: number): string {
  if (fits(ctx, text, width)) return text;
  const chars = [...text];
  while (chars.length > 0 && !fits(ctx, chars.join("").trimEnd() + ELLIPSIS, width)) chars.pop();
  return chars.join("").trimEnd() + ELLIPSIS;
}

function breakWord(ctx: CanvasRenderingContext2D, word: string, width: number, lines: string[]): string {
  let line = "";
  for (const ch of word) {
    if (!line || fits(ctx, line + ch, width)) line += ch;
    else {
      lines.push(line);
      line = ch;
    }
  }
  return line;
}

export function wrapText(ctx: CanvasRenderingContext2D, text: string, width: number, maxLines: number): string[] {
  const lines: string[] = [];
  let line = "";
  for (const word of text.split(/[^\S\u00a0]+/).filter(Boolean)) {
    const next = line ? `${line} ${word}` : word;
    if (fits(ctx, next, width)) {
      line = next;
      continue;
    }
    if (line) lines.push(line);
    line = breakWord(ctx, word, width, lines);
  }
  if (line) lines.push(line);
  if (lines.length <= maxLines) return lines;
  const kept = lines.slice(0, maxLines);
  kept[maxLines - 1] = fitText(ctx, kept[maxLines - 1] + ELLIPSIS, width);
  return kept;
}

/** `wrapText` with the lines evened out: the narrowest width that still needs as many lines as `width` does. */
export function wrapBalanced(ctx: CanvasRenderingContext2D, text: string, width: number, maxLines: number): string[] {
  const count = (w: number) => wrapText(ctx, text, w, Infinity).length;
  const n = count(width);
  if (n < 2 || n > maxLines) return wrapText(ctx, text, width, maxLines);
  let lo = 0;
  let hi = width;
  for (let i = 0; i < 12; i++) {
    const mid = (lo + hi) / 2;
    if (count(mid) <= n) hi = mid;
    else lo = mid;
  }
  return wrapText(ctx, text, hi, maxLines);
}

export function cardSize(shape: Shape): { w: number; h: number } {
  const spec = SHAPE_SPECS[shape];
  return { w: spec.width, h: spec.width / spec.ratio };
}
