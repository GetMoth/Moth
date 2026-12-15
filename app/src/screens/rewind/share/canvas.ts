import type { CoverRef } from "../../../bindings/CoverRef";
import type { ShareLead } from "../../../bindings/ShareLead";
import { MKP } from "../../../brand/mark";
import { loadCover, type Picture, type PictureLoader } from "./covers";
import { fontBody, FONT_HEAD, FONT_MONO, cardSize, drawCover, fitText, glow, linear, roundedRect, wrapText, type Box } from "./draw";
import { drawDeco, seedOf } from "./deco";
import { SHAPE_SPECS, cardStyle, shownStats, statColumns, leadSize, type CardStyle, type Ink, type Look, type Shape, type Stop, type Theme } from "./theme";

export type ShareSpec = { name: string; handle: string | null; showName: boolean; period: string; lead: ShareLead; look: Look; shape: Shape; mosaic: CoverRef[]; marks?: number[]; style?: string };

const PAD = { left: 20, right: 20, top: 18, bottom: 20 };
export const ADDRESS = "getmoth.app";
const MOON = "";

/** Draws the card's ground and border. `over` paints first, clipped to the rounded inside; the ground and then the border go in behind it, so whatever it erased shows the ground. */
export function drawFrame(ctx: CanvasRenderingContext2D, size: Box, theme: Theme, radius = 24, over?: (inner: Box) => void): Box {
  const inner = { x: 2, y: 2, w: size.w - 4, h: size.h - 4 };
  ctx.save();
  roundedRect(ctx, inner, Math.max(0, radius - 2));
  ctx.clip();
  over?.(inner);
  ctx.globalCompositeOperation = "destination-over";
  glow(ctx, inner, [1, 1], [0.8, 0.6], theme.glowB);
  glow(ctx, inner, [0, 0], [0.9, 0.6], theme.glowA);
  ctx.fillStyle = theme.base;
  ctx.fillRect(inner.x, inner.y, inner.w, inner.h);
  ctx.restore();
  ctx.save();
  ctx.globalCompositeOperation = "destination-over";
  roundedRect(ctx, size, radius);
  ctx.fillStyle = linear(ctx, size, 140, theme.border);
  ctx.fill();
  ctx.restore();
  return inner;
}

/** The mosaic's region, and the area left for the text, for a shape. On Story and Post the mosaic gives up height until the text needs no more than `textNeeds`. */
export function splitInner(inner: Box, shape: Shape, withMosaic: boolean, textNeeds = 0): { mosaic: Box | null; text: Box } {
  if (!withMosaic) return { mosaic: null, text: inner };
  const share = SHAPE_SPECS[shape].mosaic;
  if (shape === "wide") {
    const mw = inner.w * share;
    return { mosaic: { ...inner, x: inner.x + inner.w - mw, w: mw }, text: { ...inner, w: inner.w - mw } };
  }
  const mh = Math.max(0, Math.min(inner.h * share, inner.h - textNeeds));
  return { mosaic: { ...inner, h: mh }, text: { ...inner, y: inner.y + mh, h: inner.h - mh } };
}

/** The slots each shape shows best, best first: the middle of the visible row, then its sides (on Wide slot 3 fades out, so it comes last). */
const SHOWN_SLOTS: Record<Shape, number[]> = { story: [4, 3, 5], square: [4, 3, 5], wide: [4, 5, 3] };

/** The covers in drawing order: the most played game in the middle slot, the first finished ones beside it, the rest in play order; every finished cover marked. */
export function arrangeMosaic(covers: CoverRef[], finished: string[], shape: Shape): { covers: CoverRef[]; marks: number[] } {
  if (covers.length < 5) return { covers, marks: covers.flatMap((c, i) => (finished.includes(c.appid) ? [i] : [])) };
  const top = covers[0]!;
  const picked = [top, ...covers.filter((c) => c !== top && finished.includes(c.appid))].slice(0, 3);
  const slots = SHOWN_SLOTS[shape].slice(0, picked.length);
  const queue = covers.filter((c) => !picked.includes(c));
  const arranged = covers.map((_, slot) => (slots.includes(slot) ? picked[slots.indexOf(slot)]! : queue.shift()!));
  return { covers: arranged, marks: arranged.flatMap((c, i) => (finished.includes(c.appid) ? [i] : [])) };
}

/** Where the lamp specks may fall: the cover band without its fading edge, so none lands on the text. */
export const speckZone = (m: Box, shape: Shape): Box => (shape === "wide" ? { ...m, x: m.x + m.w * 0.3, w: m.w * 0.7 } : { ...m, h: m.h * 0.7 });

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

export type MosaicOptions = { region: Box; pics: Array<Picture | null>; shape: Shape; marks?: number[]; accent?: string };

const CHECK = "\ue182";

function drawFinishMark(ctx: CanvasRenderingContext2D, box: Box, region: Box, accent: string) {
  ctx.save();
  roundedRect(ctx, box, 8);
  ctx.lineWidth = 2.5;
  ctx.strokeStyle = accent;
  ctx.stroke();
  const r = Math.max(9, box.w * 0.085);
  const cx = Math.min(region.w / 2 - r - 22, box.x + box.w - r - 7);
  const cy = Math.min(region.h / 2 - r - 10, Math.max(-region.h / 2 + r + 10, box.y + box.h * 0.3));
  ctx.beginPath();
  ctx.arc(cx, cy, r, 0, Math.PI * 2);
  ctx.fillStyle = accent;
  ctx.fill();
  ctx.font = `${Math.round(r * 1.25)}px Phosphor`;
  ctx.fillStyle = "#1a1208";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText(CHECK, cx, cy + 1);
  ctx.restore();
}

/** Draws the tilted covers and fades them out by erasing, so it must run inside `drawFrame`'s `over`, before the ground. */
export function drawMosaic(ctx: CanvasRenderingContext2D, { region, pics, shape, marks = [], accent = "#ffd08c" }: MosaicOptions) {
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
    if (marks.includes(i)) drawFinishMark(ctx, box, region, accent);
  });
  ctx.restore();
  ctx.save();
  ctx.globalCompositeOperation = "destination-out";
  const erase = shape === "wide" ? ([["rgba(0,0,0,1)", 0], ["rgba(0,0,0,0.45)", 0.3], ["rgba(0,0,0,0)", 0.6]] as const) : ([["rgba(0,0,0,0)", 0.3], ["rgba(0,0,0,0.55)", 0.7], ["rgba(0,0,0,1)", 1]] as const);
  ctx.fillStyle = linear(ctx, region, shape === "wide" ? 90 : 180, erase);
  ctx.fillRect(region.x, region.y, region.w, region.h);
  ctx.restore();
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
  ctx.fillText(ADDRESS, area.x + PAD.left + 28, y + 10);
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

type LeadOptions = { area: Box; y: number; spec: ShareSpec; theme: Theme; lay: LeadLayout; style: CardStyle };

function drawLead(ctx: CanvasRenderingContext2D, { area, y, spec, theme, lay, style }: LeadOptions) {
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
  ctx.fillStyle = linear(ctx, bigBox, 180, theme.text);
  lay.lines.forEach((line, i) => ctx.fillText(line, x, bigTop + i * lay.size * 0.95));
  ctx.font = `400 13px ${fontBody()}`;
  ctx.fillStyle = ink.dim;
  ctx.fillText(fitText(ctx, spec.lead.sub, inner), x, bigTop + bigBox.h + 6);
}

const statsHeight = (n: number) => {
  const rows = Math.ceil(n / statColumns(n));
  return 12 + rows * 39 + (rows - 1) * 10;
};

function drawStats(ctx: CanvasRenderingContext2D, area: Box, y: number, spec: ShareSpec, ink: Ink) {
  const stats = spec.lead.stats.slice(0, shownStats(spec.lead.stats.length, spec.shape));
  const inner = area.w - PAD.left - PAD.right;
  const cols = statColumns(stats.length);
  const col = (inner - 8 * (cols - 1)) / cols;
  ctx.fillStyle = ink.line;
  ctx.fillRect(area.x + PAD.left, y, inner, 1);
  stats.forEach((s, i) => {
    const x = area.x + PAD.left + (i % cols) * (col + 8);
    const top = y + 12 + Math.floor(i / cols) * 49;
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

const MIN_GAP = 14;
const fixedHeight = (lay: LeadLayout, stats: number, id: number) => PAD.top + PAD.bottom + 20 + id + lay.height + stats + 18;

/** The height the text needs with the smallest gaps, so the footer always fits. */
export function textNeeds(ctx: CanvasRenderingContext2D, area: Box, spec: ShareSpec): number {
  const lay = layoutLead(ctx, area, spec);
  return fixedHeight(lay, statsHeight(shownStats(spec.lead.stats.length, spec.shape)), identityHeight(spec)) + 3 * MIN_GAP;
}

function textLayout(ctx: CanvasRenderingContext2D, area: Box, spec: ShareSpec): TextLayout {
  const lay = layoutLead(ctx, area, spec);
  const stats = statsHeight(shownStats(spec.lead.stats.length, spec.shape));
  const id = identityHeight(spec);
  const gap = Math.max(MIN_GAP, (area.h - fixedHeight(lay, stats, id)) / 3);
  const idY = area.y + PAD.top + 20 + gap;
  const leadY = idY + id;
  const statsY = leadY + lay.height + gap;
  const footY = statsY + stats + gap;
  return { lay, idY, leadY, statsY, footY, stats, id };
}

function drawText(ctx: CanvasRenderingContext2D, area: Box, spec: ShareSpec, theme: Theme, style: CardStyle) {
  const ink = style.ink;
  drawHead(ctx, area, spec, style);
  const t = textLayout(ctx, area, spec);
  drawIdentity(ctx, area, t.idY, spec, ink);
  drawLead(ctx, { area, y: t.leadY, spec, theme, lay: t.lay, style });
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
  let text: Box = size;
  let specks: Box | null = null;
  const inner = drawFrame(ctx, size, theme, style.radius, (inside) => {
    const split = splitInner(inside, spec.shape, spec.mosaic.length > 0, textNeeds(ctx, inside, spec));
    text = split.text;
    specks = split.mosaic && speckZone(split.mosaic, spec.shape);
    if (split.mosaic) drawMosaic(ctx, { region: split.mosaic, pics, shape: spec.shape, marks: spec.marks, accent: style.ink.accent });
  });
  drawDeco(ctx, style.deco, specks ?? inner, Math.max(0, style.radius - 2), decoSeed(spec));
  drawText(ctx, text, spec, theme, style);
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
