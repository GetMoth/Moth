import { drawFrame, drawMark, drawMosaic, toBlob, ShareRenderError, type RenderDeps } from "../../rewind/share/canvas";
import { loadCover } from "../../rewind/share/covers";
import { fontBody, FONT_HEAD, FONT_MONO, linear, wrapText, type Box } from "../../rewind/share/draw";
import { THEMES } from "../../rewind/share/theme";
import type { Picture } from "../../rewind/share/covers";
import { FIRST_RUN_SIZES, MOSAIC_COVERS, type FirstRunShareSpec } from "./spec";


const PAD = 22;
const MUTED = "#c9c4da";
const FAINT = "#a59fbc";
const INK = "#eeeaf7";

const mosaicShare = { portrait: 0.3, landscape: 0.4 } as const;

export function layoutRegions(spec: FirstRunShareSpec, inner: Box): { mosaic: Box | null; text: Box } {
  if (spec.covers.length === 0) return { mosaic: null, text: inner };
  if (spec.shape === "landscape") {
    const mw = inner.w * mosaicShare.landscape;
    return { mosaic: { ...inner, x: inner.x + inner.w - mw, w: mw }, text: { ...inner, w: inner.w - mw } };
  }
  const mh = inner.h * mosaicShare.portrait;
  return { mosaic: { ...inner, h: mh }, text: { ...inner, y: inner.y + mh, h: inner.h - mh } };
}

export const identityHeight = (spec: FirstRunShareSpec): number => (spec.showName && spec.name ? (spec.handle ? 46 : 26) : 0);

function drawIdentity(ctx: CanvasRenderingContext2D, x: number, y: number, width: number, spec: FirstRunShareSpec) {
  if (!spec.showName || !spec.name) return;
  ctx.textBaseline = "top";
  ctx.font = `600 20px ${FONT_HEAD}`;
  ctx.fillStyle = INK;
  ctx.fillText(spec.name, x, y, width);
  if (!spec.handle) return;
  ctx.font = `500 12px ${FONT_MONO}`;
  ctx.fillStyle = MUTED;
  ctx.fillText(`@${spec.handle}`, x, y + 25);
}

function drawHead(ctx: CanvasRenderingContext2D, x: number, y: number, right: number, title: string) {
  drawMark(ctx, x, y, 20);
  ctx.textBaseline = "middle";
  ctx.textAlign = "left";
  ctx.fillStyle = INK;
  ctx.font = `600 14px ${FONT_HEAD}`;
  ctx.fillText("moth", x + 28, y + 10);
  ctx.textAlign = "right";
  ctx.font = `500 11px ${FONT_MONO}`;
  ctx.fillStyle = MUTED;
  ctx.fillText(title, right, y + 10);
  ctx.textAlign = "left";
}

type StatsLayout = { cols: number; cell: number; height: number };

export function statsLayout(count: number, width: number, shape: FirstRunShareSpec["shape"]): StatsLayout {
  const cols = shape === "landscape" ? Math.max(1, Math.min(3, count)) : Math.max(1, Math.min(2, count));
  const rows = Math.ceil(count / cols);
  return { cols, cell: (width - (cols - 1) * 12) / cols, height: count === 0 ? 0 : 10 + rows * 40 + (rows - 1) * 8 };
}

function drawStats(ctx: CanvasRenderingContext2D, x: number, y: number, width: number, spec: FirstRunShareSpec) {
  if (spec.stats.length === 0) return;
  const lay = statsLayout(spec.stats.length, width, spec.shape);
  ctx.fillStyle = "rgba(238,234,247,.14)";
  ctx.fillRect(x, y, width, 1);
  ctx.textBaseline = "top";
  spec.stats.forEach((s, i) => {
    const cx = x + (i % lay.cols) * (lay.cell + 12);
    const top = y + 10 + Math.floor(i / lay.cols) * 48;
    ctx.font = `500 17px ${FONT_MONO}`;
    ctx.fillStyle = INK;
    ctx.fillText(s.value, cx, top, lay.cell);
    ctx.font = `400 11px ${fontBody()}`;
    ctx.fillStyle = FAINT;
    ctx.fillText(s.label, cx, top + 22, lay.cell);
  });
}

function drawText(ctx: CanvasRenderingContext2D, area: Box, spec: FirstRunShareSpec, theme: (typeof THEMES)["dusk"]) {
  const x = area.x + PAD;
  const width = area.w - PAD * 2;
  const top = area.y + 16;
  drawHead(ctx, x, top, area.x + area.w - PAD, spec.title);
  const id = identityHeight(spec);
  const numberSize = spec.shape === "landscape" ? 60 : 54;
  ctx.font = `600 ${numberSize}px ${FONT_HEAD}`;
  const numberWidth = ctx.measureText(spec.bigNumber).width;
  ctx.font = `400 12px ${fontBody()}`;
  const subLines = wrapText(ctx, spec.sub, width, 2);
  const subHeight = subLines.length * 17;
  const stats = statsLayout(spec.stats.length, width, spec.shape).height;
  const used = 20 + id + numberSize + 8 + subHeight + stats;
  const gap = Math.max(8, (area.h - 16 - 16 - used) / 4);

  let y = top + 20 + gap;
  drawIdentity(ctx, x, y, width, spec);
  y += id + (id ? 4 : 0);
  ctx.textBaseline = "top";
  ctx.font = `600 ${numberSize}px ${FONT_HEAD}`;
  ctx.fillStyle = linear(ctx, { x, y, w: numberWidth, h: numberSize }, 180, theme.text);
  ctx.fillText(spec.bigNumber, x, y);
  ctx.font = `600 18px ${FONT_HEAD}`;
  ctx.fillStyle = INK;
  ctx.textBaseline = "alphabetic";
  ctx.fillText(spec.bigUnit, x + numberWidth + 10, y + numberSize * 0.86);
  ctx.textBaseline = "top";
  y += numberSize + 8;
  ctx.font = `400 12px ${fontBody()}`;
  ctx.fillStyle = MUTED;
  subLines.forEach((line, i) => ctx.fillText(line, x, y + i * 17));
  y += subHeight + gap;
  drawStats(ctx, x, y, width, spec);
}

/** Draws the card at 1 unit = 1 CSS px of the preview; the caller scales the context. Never draws a name or handle when `showName` is off. */
export function drawFirstRunCard(ctx: CanvasRenderingContext2D, spec: FirstRunShareSpec, pics: Array<Picture | null>) {
  const theme = THEMES.dusk;
  const { w, h } = FIRST_RUN_SIZES[spec.shape];
  const inner = drawFrame(ctx, { x: 0, y: 0, w, h }, theme, 24, (inside) => {
    const { mosaic } = layoutRegions(spec, inside);
    if (mosaic) drawMosaic(ctx, { region: mosaic, pics, shape: spec.shape === "landscape" ? "wide" : "story" });
  });
  drawText(ctx, layoutRegions(spec, inner).text, spec, theme);
}

export async function renderFirstRunImage(spec: FirstRunShareSpec, deps: RenderDeps): Promise<Blob> {
  await deps.fontsReady();
  const covers = spec.covers.slice(0, MOSAIC_COVERS);
  const pics = await Promise.all(covers.map((c) => loadCover(c, deps.load)));
  const { w, h, png } = FIRST_RUN_SIZES[spec.shape];
  const canvas = deps.makeCanvas(png.w, png.h);
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new ShareRenderError("canvas");
  ctx.scale(png.w / w, png.h / h);
  drawFirstRunCard(ctx, { ...spec, covers }, pics);
  return toBlob(canvas);
}
