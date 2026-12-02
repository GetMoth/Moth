import type { CoverRef } from "../../../bindings/CoverRef";
import type { ShareLead } from "../../../bindings/ShareLead";
import { MKP } from "../../../brand/mark";
import { loadCover, type Picture, type PictureLoader } from "./covers";
import { fontBody, FONT_HEAD, FONT_MONO, cardSize, drawCover, fitText, glow, linear, roundedRect, withAlpha, wrapText, type Box } from "./draw";
import { drawDeco, seedOf } from "./deco";
import { SHAPE_SPECS, cardStyle, leadSize, type CardStyle, type Ink, type Look, type Shape, type Stop, type Theme } from "./theme";

export type ShareSpec = { name: string; handle: string | null; showName: boolean; period: string; lead: ShareLead; look: Look; shape: Shape; mosaic: CoverRef[]; style?: string };


const PAD = { left: 20, right: 20, top: 18, bottom: 20 };
const MOON = "";

export function drawFrame(ctx: CanvasRenderingContext2D, size: Box, theme: Theme, radius = 24): Box {
  roundedRect(ctx, size, radius);
  ctx.fillStyle = linear(ctx, size, 140, theme.border);
  ctx.fill();
  const inner = { x: 2, y: 2, w: size.w - 4, h: size.h - 4 };
  roundedRect(ctx, inner, Math.max(0, radius - 2));
  ctx.fillStyle = theme.base;
  ctx.fill();
  ctx.save();
  ctx.clip();
  glow(ctx, inner, [0, 0], [0.9, 0.6], theme.glowA);
  glow(ctx, inner, [1, 1], [0.8, 0.6], theme.glowB);
  ctx.restore();
  return inner;
}

/** The mosaic's region, and the area left for the text, for a shape. */
export function splitInner(inner: Box, shape: Shape, withMosaic: boolean): { mosaic: Box | null; text: Box } {
  if (!withMosaic) return { mosaic: null, text: inner };
  const share = SHAPE_SPECS[shape].mosaic;
  if (shape === "wide") {
    const mw = inner.w * share;
    return { mosaic: { ...inner, x: inner.x + inner.w - mw, w: mw }, text: { ...inner, w: inner.w - mw } };
  }
  const mh = inner.h * share;
  return { mosaic: { ...inner, h: mh }, text: { ...inner, y: inner.y + mh, h: inner.h - mh } };
}

const MOSAIC_GAP = 8;

/** The cover boxes of the mosaic, in the rotated space centred on the region. */
export function mosaicCells(region: Box, count: number): Box[] {
  const gridW = region.w * 1.4;
  const cell = (gridW - 2 * MOSAIC_GAP) / 3;
  const rows = Math.ceil(count / 3);
  const top = -(rows * cell * 1.5 + (rows - 1) * MOSAIC_GAP) / 2;
  return Array.from({ length: count }, (_, i) => ({
    x: -gridW / 2 + (i % 3) * (cell + MOSAIC_GAP),
    y: top + Math.floor(i / 3) * (cell * 1.5 + MOSAIC_GAP),
    w: cell,
    h: cell * 1.5,
  }));
}

export type MosaicOptions = { region: Box; pics: Array<Picture | null>; theme: Theme; shape: Shape };

export function drawMosaic(ctx: CanvasRenderingContext2D, { region, pics, theme, shape }: MosaicOptions) {
  ctx.save();
  ctx.beginPath();
  ctx.rect(region.x, region.y, region.w, region.h);
  ctx.clip();
  ctx.translate(region.x + region.w / 2, region.y + region.h / 2);
  ctx.rotate((-10 * Math.PI) / 180);
  mosaicCells(region, pics.length).forEach((box, i) => {
    const pic = pics[i];
    ctx.save();
    roundedRect(ctx, box, 8);
    ctx.clip();
    if (pic) drawCover(ctx, pic, box);
    ctx.restore();
  });
  ctx.restore();
  const clear = withAlpha(theme.base, 0);
  const stops = shape === "wide" ? ([[theme.base, 0], [clear, 0.6]] as const) : ([[clear, 0.3], [theme.base, 1]] as const);
  ctx.fillStyle = linear(ctx, region, shape === "wide" ? 90 : 180, stops);
  ctx.fillRect(region.x, region.y, region.w, region.h);
}

const AMBER_MARK: readonly Stop[] = [["#fff1d6", 0], ["#ffd08c", 0.2], ["#ffb347", 0.58], ["#d9581f", 1]];

export function drawMark(ctx: CanvasRenderingContext2D, x: number, y: number, size: number, stops: readonly Stop[] = AMBER_MARK) {
  if (typeof Path2D === "undefined") return;
  const g = ctx.createLinearGradient(0, 0, 0, 933);
  stops.forEach(([c, at]) => g.addColorStop(at, c));
  ctx.save();
  ctx.translate(x, y);
  ctx.scale(size / 961, size / 933);
  ctx.fillStyle = g;
  ctx.fill(new Path2D(MKP.head));
  ctx.fill(new Path2D(MKP.wings), "evenodd");
  ctx.restore();
}

function drawHead(ctx: CanvasRenderingContext2D, area: Box, spec: ShareSpec, style: CardStyle) {
  const ink = style.ink;
  const y = area.y + PAD.top;
  drawMark(ctx, area.x + PAD.left, y, 20, style.mark);
  ctx.textBaseline = "middle";
  ctx.fillStyle = ink.text;
  ctx.font = `600 14px ${FONT_HEAD}`;
  ctx.textAlign = "left";
  ctx.fillText("moth", area.x + PAD.left + 28, y + 10);
  ctx.font = `500 12px ${FONT_MONO}`;
  ctx.fillStyle = ink.dim;
  ctx.textAlign = "right";
  ctx.fillText(spec.period, area.x + area.w - PAD.right, y + 10);
  ctx.textAlign = "left";
}

const identityHeight = (spec: ShareSpec) => (spec.showName ? (spec.handle ? 42 : 22) + 14 : 0);

function drawIdentity(ctx: CanvasRenderingContext2D, area: Box, y: number, spec: ShareSpec, ink: Ink) {
  if (!spec.showName) return;
  const x = area.x + PAD.left;
  ctx.textBaseline = "top";
  ctx.font = `600 22px ${FONT_HEAD}`;
  ctx.fillStyle = ink.text;
  ctx.fillText(spec.name, x, y, area.w - PAD.left - PAD.right);
  if (!spec.handle) return;
  ctx.font = `500 13px ${FONT_MONO}`;
  ctx.fillStyle = ink.dim;
  ctx.fillText(`@${spec.handle}`, x, y + 26);
}

export type LeadLayout = { lines: string[]; size: number; height: number };

export function layoutLead(ctx: CanvasRenderingContext2D, area: Box, spec: ShareSpec): LeadLayout {
  const size = leadSize(spec.lead.key, spec.shape, false);
  ctx.font = `600 ${size}px ${FONT_HEAD}`;
  const lines = wrapText(ctx, spec.lead.big, area.w - PAD.left - PAD.right, 3);
  return { lines, size, height: 16 + 6 + lines.length * size * 0.95 + 6 + 16 };
}

type LeadOptions = { area: Box; y: number; spec: ShareSpec; theme: Theme; lay: LeadLayout; style: CardStyle; inner: Box };

function drawLead(ctx: CanvasRenderingContext2D, { area, y, spec, theme, lay, style, }: LeadOptions) {
  const ink = style.ink;
  const x = area.x + PAD.left;
  ctx.textBaseline = "top";
  ctx.font = `500 13px ${fontBody()}`;
  ctx.fillStyle = ink.dim;
  const inner = area.w - PAD.left - PAD.right;
  ctx.fillText(fitText(ctx, spec.lead.kicker, inner), x, y);
  const bigTop = y + 22;
  const bigBox = { x, y: bigTop, w: area.w, h: lay.lines.length * lay.size * 0.95 };
  ctx.font = `600 ${lay.size}px ${FONT_HEAD}`;
  ctx.font = `600 ${lay.size}px ${FONT_HEAD}`;
  ctx.fillStyle = linear(ctx, bigBox, 180, theme.text);
  lay.lines.forEach((line, i) => ctx.fillText(line, x, bigTop + i * lay.size * 0.95));
  ctx.font = `400 13px ${fontBody()}`;
  ctx.fillStyle = ink.dim;
  ctx.fillText(fitText(ctx, spec.lead.sub, inner), x, bigTop + bigBox.h + 6);
}

const statsHeight = (n: number) => 12 + Math.ceil(n / 3) * 39 + (Math.ceil(n / 3) - 1) * 10;

function drawStats(ctx: CanvasRenderingContext2D, area: Box, y: number, spec: ShareSpec, ink: Ink) {
  const stats = spec.lead.stats.slice(0, SHAPE_SPECS[spec.shape].stats);
  const inner = area.w - PAD.left - PAD.right;
  const col = (inner - 16) / 3;
  ctx.fillStyle = ink.line;
  ctx.fillRect(area.x + PAD.left, y, inner, 1);
  stats.forEach((s, i) => {
    const x = area.x + PAD.left + (i % 3) * (col + 8);
    const top = y + 12 + Math.floor(i / 3) * 49;
    ctx.font = `500 18px ${FONT_MONO}`;
    ctx.fillStyle = ink.text;
    ctx.fillText(fitText(ctx, s.value, col), x, top);
    ctx.font = `400 12px ${fontBody()}`;
    ctx.fillStyle = ink.faint;
    ctx.fillText(fitText(ctx, s.label, col), x, top + 24);
  });
}

function drawFoot(ctx: CanvasRenderingContext2D, area: Box, y: number, spec: ShareSpec, ink: Ink) {
  const x = area.x + PAD.left;
  ctx.font = "15px Phosphor";
  ctx.fillStyle = ink.accent;
  ctx.fillText(MOON, x, y);
  ctx.font = `500 13px ${fontBody()}`;
  ctx.fillStyle = ink.text;
  ctx.fillText(fitText(ctx, spec.lead.footer, area.w - PAD.left - PAD.right - 23), x + 23, y);
}

type TextLayout = { lay: LeadLayout; idY: number; leadY: number; statsY: number; footY: number; stats: number; id: number };

function textLayout(ctx: CanvasRenderingContext2D, area: Box, spec: ShareSpec): TextLayout {
  const lay = layoutLead(ctx, area, spec);
  const stats = statsHeight(Math.min(spec.lead.stats.length, SHAPE_SPECS[spec.shape].stats));
  const id = identityHeight(spec);
  const free = area.h - PAD.top - PAD.bottom - 20 - id - lay.height - stats - 18;
  const lifted = false;
  const bottom = area.y + area.h - 31;
  const fixed = area.y + PAD.top + 20 + id + lay.height + stats;
  const gap = lifted ? Math.max(4, Math.min(Math.max(14, free / 3), (bottom - 14 - fixed) / 2)) : Math.max(14, free / 3);
  const idY = area.y + PAD.top + 20 + gap;
  const leadY = idY + id;
  const statsY = leadY + lay.height + gap;
  const footY = statsY + stats + gap;
  return { lay, idY, leadY, statsY, footY: lifted ? bottom : footY, stats, id };
}

/** The rectangles the card's text fills (head, name, lead, each stat, footer), so a decoration can keep clear of them. */
export function textBoxes(ctx: CanvasRenderingContext2D, area: Box, spec: ShareSpec): Box[] {
  const t = textLayout(ctx, area, spec);
  const x = area.x + PAD.left;
  const w = area.w - PAD.left - PAD.right;
  const col = (w - 16) / 3;
  const stats = spec.lead.stats.slice(0, SHAPE_SPECS[spec.shape].stats).map((s, i): Box => {
    ctx.font = `500 18px ${FONT_MONO}`;
    const value = ctx.measureText(fitText(ctx, s.value, col)).width;
    ctx.font = `400 12px ${fontBody()}`;
    const label = ctx.measureText(fitText(ctx, s.label, col)).width;
    return { x: x + (i % 3) * (col + 8), y: t.statsY + 12 + Math.floor(i / 3) * 49, w: Math.max(value, label), h: 39 };
  });
  ctx.font = `500 13px ${fontBody()}`;
  const foot = 23 + ctx.measureText(fitText(ctx, spec.lead.footer, w - 23)).width;
  const boxes = [{ x, y: area.y + PAD.top, w, h: 20 }, { x, y: t.leadY, w, h: t.lay.height }, { x, y: t.statsY, w, h: 1 }, ...stats, { x, y: t.footY, w: foot, h: 16 }];
  return t.id ? [...boxes, { x, y: t.idY, w, h: t.id }] : boxes;
}

function drawText(ctx: CanvasRenderingContext2D, area: Box, spec: ShareSpec, theme: Theme, style: CardStyle, inner: Box = area) {
  const ink = style.ink;
  drawHead(ctx, area, spec, style);
  const t = textLayout(ctx, area, spec);
  drawIdentity(ctx, area, t.idY, spec, ink);
  drawLead(ctx, { area, y: t.leadY, spec, theme, lay: t.lay, style, inner });
  drawStats(ctx, area, t.statsY, spec, ink);
  drawFoot(ctx, area, t.footY, spec, ink);
}

/** The effect's seed: the same card always draws the same glitter, frost or stars. */
export const decoSeed = (spec: Pick<ShareSpec, "style" | "look" | "shape" | "period">) => seedOf(`${spec.style ?? "night"}|${spec.look}|${spec.shape}|${spec.period}`);

/** Draws the whole card at 1 unit = 1 CSS px of the preview; the caller scales the context. */
export function drawShareCard(ctx: CanvasRenderingContext2D, spec: ShareSpec, pics: Array<Picture | null>) {
  const style = cardStyle(spec.style ?? "night");
  const theme = style.looks[spec.look];
  const size = { x: 0, y: 0, ...cardSize(spec.shape) };
  const inner = drawFrame(ctx, size, theme, style.radius);
  const { mosaic, text } = splitInner(inner, spec.shape, spec.mosaic.length > 0);
  if (mosaic) drawMosaic(ctx, { region: mosaic, pics, theme, shape: spec.shape });
  drawDeco(ctx, style.deco, inner, Math.max(0, style.radius - 2), decoSeed(spec));
  drawText(ctx, text, spec, theme, style, inner);
}

export type CanvasFactory = (width: number, height: number) => HTMLCanvasElement;

export type RenderDeps = { load: PictureLoader; makeCanvas: CanvasFactory; fontsReady: (text?: string) => Promise<void> };

/** Why a render failed; the caller words it from the Rewind copy. */
export class ShareRenderError extends Error {
  constructor(readonly reason: "encode" | "canvas") {
    super(reason);
  }
}

export function toBlob(canvas: HTMLCanvasElement): Promise<Blob> {
  return new Promise((resolve, reject) => {
    canvas.toBlob((b) => (b ? resolve(b) : reject(new ShareRenderError("encode"))), "image/png");
  });
}

export async function renderShareImage(spec: ShareSpec, deps: RenderDeps): Promise<Blob> {
  await deps.fontsReady(JSON.stringify(spec));
  const pics = await Promise.all(spec.mosaic.slice(0, 9).map((c) => loadCover(c, deps.load)));
  const { w, h } = cardSize(spec.shape);
  const scale = SHAPE_SPECS[spec.shape].png / w;
  const canvas = deps.makeCanvas(Math.round(w * scale), Math.round(h * scale));
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new ShareRenderError("canvas");
  ctx.scale(scale, scale);
  drawShareCard(ctx, { ...spec, mosaic: spec.mosaic.slice(0, 9) }, pics);
  return toBlob(canvas);
}
