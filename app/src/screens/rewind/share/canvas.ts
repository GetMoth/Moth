import type { CoverRef } from "../../../bindings/CoverRef";
import type { ShareLead } from "../../../bindings/ShareLead";
import { MKP } from "../../../brand/mark";
import { loadCover, type Picture, type PictureLoader } from "./covers";
import { fontBody, FONT_HEAD, FONT_MONO, cardSize, drawCover, fitText, glow, linear, roundedRect, wrapBalanced, type Box } from "./draw";
import { drawDeco, seedOf } from "./deco";
import { SHAPE_SPECS, cardStyle, shownStats, tickInk, type CardStyle, type Look, type Shape, type Stop, type Theme } from "./theme";
import { WALL_COVER_RATIO, WALL_FADE, WALL_TILT, WALL_WIDE_WIDTH, placeWall } from "./wall";

export type ShareSpec = { name: string; handle: string | null; showName: boolean; period: string; lead: ShareLead; look: Look; shape: Shape; mosaic: CoverRef[]; marks?: number[]; style?: string };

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

export type MosaicOptions = { region: Box; pics: Array<Picture | null>; shape: Shape };

/** Draws the tilted covers and fades them out by erasing, so it must run inside `drawFrame`'s `over`, before the ground. */
export function drawMosaic(ctx: CanvasRenderingContext2D, { region, pics, shape }: MosaicOptions) {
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

type Sizing = { x: number; w: number; bottom: number; top: number; full: number; who: number; leadTop: number; leadBottom: number; statsPad: number; brand: number; date: number; brandGap: number; foot: number; footGap: number; footTop: number };

const SIZING: Record<Shape, Sizing> = {
  story: { x: 20, w: 260, bottom: 17, top: 18, full: 84, who: 10, leadTop: 6, leadBottom: 12, statsPad: 11, brand: 14, date: 12, brandGap: 7, foot: 13, footGap: 7, footTop: 13 },
  square: { x: 24, w: 372, bottom: 20, top: 18, full: 74, who: 7, leadTop: 4, leadBottom: 9, statsPad: 9, brand: 14, date: 12, brandGap: 7, foot: 13, footGap: 7, footTop: 13 },
  wide: { x: 24, w: 222, bottom: 18, top: 18, full: 72, who: 0, leadTop: 0, leadBottom: 0, statsPad: 11, brand: 13, date: 11, brandGap: 6, foot: 12, footGap: 6, footTop: 0 },
};

const TEXT_LEADS = ["game", "title", "type"];
const LEAD_GAP = 12;
const STAT_GAP = 14;
const ROW_GAP = 9;
const NAME_ROW = 22;
const BRAND_ROW = 20;
const LEAD_LINE = 1.3;
const KICKER_LINE = 1.25;

type Face = { ctx: CanvasRenderingContext2D; spec: ShareSpec; style: CardStyle; theme: Theme; rtl: boolean; x: number; w: number; sz: Sizing };
type Block = { before: number; height: number; after: number; paint: (y: number) => void };
type Run = { end?: boolean; spacing?: number };

const heading = (px: number) => `600 ${px}px ${FONT_HEAD}`;
const body = (weight: number, px: number) => `${weight} ${px}px ${fontBody()}`;
const mono = (px: number) => `500 ${px}px ${FONT_MONO}`;
const ICON = "15px Phosphor";

/** A line box of height `lh` (the font's own when left out): how far the baseline sits below its top and the height under it. */
function lineBox(ctx: CanvasRenderingContext2D, font: string, lh?: number) {
  ctx.font = font;
  const m = ctx.measureText("Hg");
  const height = lh ?? m.fontBoundingBoxAscent + m.fontBoundingBoxDescent;
  const above = (height - m.fontBoundingBoxAscent - m.fontBoundingBoxDescent) / 2 + m.fontBoundingBoxAscent;
  return { height, above, below: height - above };
}

function measure({ ctx }: Face, s: string, font: string, spacing = 0): number {
  ctx.font = font;
  ctx.letterSpacing = `${spacing}px`;
  const w = ctx.measureText(s).width;
  ctx.letterSpacing = "0px";
  return w;
}

function clip({ ctx }: Face, s: string, width: number, font: string, spacing = 0): string {
  ctx.font = font;
  ctx.letterSpacing = `${spacing}px`;
  const out = fitText(ctx, s, width);
  ctx.letterSpacing = "0px";
  return out;
}

function lines({ ctx }: Face, s: string, width: number, font: string, max: number, spacing = 0): string[] {
  ctx.font = font;
  ctx.letterSpacing = `${spacing}px`;
  const out = wrapBalanced(ctx, s, width, max);
  ctx.letterSpacing = "0px";
  return out;
}

/** Draws `s` from the text box's start edge (its end edge with `end`), `offset` in; right to left mirrors it. */
function run(f: Face, s: string, offset: number, baseline: number, font: string, fill: string | CanvasGradient, { end = false, spacing = 0 }: Run = {}) {
  const { ctx } = f;
  const right = f.rtl !== end;
  ctx.font = font;
  ctx.letterSpacing = `${spacing}px`;
  ctx.fillStyle = fill;
  ctx.textAlign = right ? "right" : "left";
  ctx.fillText(s, right ? f.x + f.w - offset : f.x + offset, baseline);
  ctx.letterSpacing = "0px";
}

/** Game names stay on one line. */
const keepNames = (s: string, names: string[]) => names.filter((n) => n.length <= 18).reduce((t, n) => t.replace(n, n.replaceAll(" ", "\u00a0")), s);

function brandBlock(f: Face): Block {
  const { ctx, sz, style } = f;
  const { ink } = style;
  return {
    before: 0,
    height: BRAND_ROW,
    after: 0,
    paint(y) {
      drawMark(ctx, f.rtl ? f.x + f.w - 20 : f.x, y, 20, style.mark);
      const at = (font: string) => {
        const box = lineBox(ctx, font);
        return y + (BRAND_ROW - box.height) / 2 + box.above;
      };
      const address = heading(sz.brand);
      run(f, ADDRESS, 20 + sz.brandGap, at(address), address, ink.text);
      ctx.globalAlpha = 0.85;
      run(f, f.spec.period, 0, at(mono(sz.date)), mono(sz.date), ink.text, { end: true });
      ctx.globalAlpha = 1;
    },
  };
}

function whoBlock(f: Face): Block {
  const { ctx, spec, style } = f;
  const name = heading(18);
  const handle = mono(12);
  const spacing = -0.03 * 18;
  const nameW = measure(f, spec.name, name, spacing);
  const handleText = spec.handle ? `@${spec.handle}` : null;
  const withHandle = handleText !== null && nameW + 7 + measure(f, handleText, handle) <= f.w;
  return {
    before: f.sz.who,
    height: NAME_ROW,
    after: 0,
    paint(y) {
      const baseline = y + Math.max(lineBox(ctx, name, 18 * 1.2).above, lineBox(ctx, handle).above);
      run(f, clip(f, spec.name, f.w, name, spacing), 0, baseline, name, style.ink.text, { spacing });
      if (!withHandle) return;
      ctx.direction = "ltr";
      run(f, handleText, nameW + 7, baseline, handle, style.ink.dim);
      ctx.direction = f.rtl ? "rtl" : "ltr";
    },
  };
}

type Foot = { width: number; height: number; paint: (y: number, offset: number) => void };

function footRun(f: Face, room: number): Foot {
  const { ctx, sz, style, spec } = f;
  const font = body(500, sz.foot);
  const icon = lineBox(ctx, ICON);
  ctx.font = ICON;
  const iconW = ctx.measureText(MOON).width;
  const text = clip(f, spec.lead.footer, room - iconW - sz.footGap, font);
  const label = lineBox(ctx, font);
  const height = Math.max(icon.height, label.height);
  return {
    width: iconW + sz.footGap + measure(f, text, font),
    height,
    paint(y, offset) {
      run(f, MOON, offset, y + (height - icon.height) / 2 + icon.above, ICON, style.ink.accent);
      run(f, text, offset + iconW + sz.footGap, y + (height - label.height) / 2 + label.above, font, style.ink.text);
    },
  };
}

function numberSize(f: Face, unit: number, beside: number): { size: number; stacked: boolean } {
  const { full } = f.sz;
  if (f.spec.shape === "square") return { size: Math.round(Math.min(full, (f.w - 190) / unit)), stacked: false };
  const stacked = unit * full + LEAD_GAP + beside > f.w;
  return { size: Math.round(Math.min(full * (stacked ? 0.85 : 1), f.w / unit)), stacked };
}

function leadBlock(f: Face, names: string[]): Block {
  const { ctx, spec, sz, style, theme } = f;
  const { lead, shape } = spec;
  const { ink } = style;
  const before = !spec.showName && shape !== "wide" ? 13 : sz.leadTop;
  const sub = keepNames(lead.sub, names);
  const subFont = body(400, 13);
  const kickFont = body(600, 15);
  const subBox = lineBox(ctx, subFont, 13 * LEAD_LINE);
  const kickBox = lineBox(ctx, kickFont, 15 * KICKER_LINE);
  const foot = shape === "square" ? footRun(f, f.w) : null;
  const gradient = (top: number, h: number) => linear(ctx, { x: 0, y: top, w: 1, h }, 180, theme.text);

  if (TEXT_LEADS.includes(lead.key)) {
    const size = lead.big.length > 30 ? (shape === "wide" ? 18 : 21) : lead.big.length > 16 ? 26 : 32;
    const spacing = -0.045 * size;
    const font = heading(size);
    const kickRow = lineBox(ctx, body(500, 13));
    const kickH = Math.max(kickRow.height, foot?.height ?? 0);
    const kicker = clip(f, lead.kicker, foot ? f.w - STAT_GAP - foot.width : f.w, body(500, 13));
    const bigLines = lines(f, lead.big, f.w, font, 3, spacing);
    const subLines = lines(f, sub, f.w, subFont, 3);
    const lh = size * 1.16;
    const metrics = lineBox(ctx, font);
    return {
      before,
      height: kickH + 3 + bigLines.length * lh + 3 + 3 + subLines.length * subBox.height,
      after: sz.leadBottom,
      paint(y) {
        run(f, kicker, 0, y + kickRow.above + (kickH - kickRow.height) / 2, body(500, 13), ink.dim);
        foot?.paint(y + (kickH - foot.height) / 2, f.w - foot.width);
        const top = y + kickH + 3;
        bigLines.forEach((line, i) => {
          const baseline = top + i * lh + (lh - metrics.height) / 2 + metrics.above;
          run(f, line, 0, baseline, font, gradient(baseline - metrics.above, metrics.height), { spacing });
        });
        const subTop = top + bigLines.length * lh + 6;
        subLines.forEach((line, i) => run(f, line, 0, subTop + i * subBox.height + subBox.above, subFont, ink.dim));
      },
    };
  }

  const unit = (measure(f, lead.big, heading(100), -4.5) + 4.5) / 100;
  const beside = shape === "wide" ? measure(f, lead.kicker, kickFont) : 100;
  const { size, stacked } = numberSize(f, unit, beside);
  const bigH = size * 0.95;
  const bigW = unit * size;
  const bigFont = heading(size);
  const bigBox = lineBox(ctx, bigFont, bigH);
  const paintBig = (y: number) => run(f, lead.big, 0, y + bigBox.above, bigFont, gradient(y, bigH), { spacing: -0.045 * size });

  if (stacked) {
    const kickW = measure(f, lead.kicker, kickFont);
    const oneLine = kickW + 6 + measure(f, sub, subFont) <= f.w;
    const kickLines = oneLine ? [lead.kicker] : lines(f, lead.kicker, f.w, kickFont, 3);
    const subLines = oneLine ? [sub] : lines(f, sub, f.w, subFont, 3);
    const above = Math.max(kickBox.above, oneLine ? subBox.above : 0);
    const sayH = oneLine ? above + Math.max(kickBox.below, subBox.below) : kickLines.length * kickBox.height + subLines.length * subBox.height;
    return {
      before,
      height: bigH + 3 + sayH,
      after: sz.leadBottom,
      paint(y) {
        paintBig(y);
        const top = y + bigH + 3;
        if (oneLine) {
          run(f, lead.kicker, 0, top + above, kickFont, ink.text);
          run(f, sub, kickW + 6, top + above, subFont, ink.dim);
          return;
        }
        kickLines.forEach((line, i) => run(f, line, 0, top + i * kickBox.height + kickBox.above, kickFont, ink.text));
        const subTop = top + kickLines.length * kickBox.height;
        subLines.forEach((line, i) => run(f, line, 0, subTop + i * subBox.height + subBox.above, subFont, ink.dim));
      },
    };
  }

  const sayW = f.w - bigW - LEAD_GAP;
  const kickLines = lines(f, lead.kicker, sayW, kickFont, 3);
  const subLines = lines(f, sub, sayW, subFont, 4);
  const footH = foot ? 2 + 5 + foot.height : 0;
  const sayH = kickLines.length * kickBox.height + 2 + subLines.length * subBox.height + footH;
  const height = Math.max(bigH, sayH);
  return {
    before,
    height,
    after: sz.leadBottom,
    paint(y) {
      paintBig(y + (height - bigH) / 2);
      const top = y + (height - sayH) / 2;
      const x = bigW + LEAD_GAP;
      kickLines.forEach((line, i) => run(f, line, x, top + i * kickBox.height + kickBox.above, kickFont, ink.text));
      const subTop = top + kickLines.length * kickBox.height + 2;
      subLines.forEach((line, i) => run(f, line, x, subTop + i * subBox.height + subBox.above, subFont, ink.dim));
      foot?.paint(subTop + subLines.length * subBox.height + 2 + 5, x);
    },
  };
}

function statColumns(f: Face, stats: ShareLead["stats"]): { cols: number; widths: number[] } {
  const label = body(400, 12);
  const value = mono(18);
  const cell = stats.map((s) => Math.max(measure(f, s.label, label), measure(f, s.value, value)));
  const long = f.spec.shape === "story" && stats.length === 4 && cell.reduce((a, b) => a + b, 0) > f.w - 3 * STAT_GAP;
  const cols = stats.length === 6 ? 3 : long ? 2 : stats.length;
  if (long) return { cols, widths: [(f.w - STAT_GAP) / 2, (f.w - STAT_GAP) / 2] };
  const widths = Array.from({ length: cols }, (_, c) => Math.max(...cell.filter((_, i) => i % cols === c)));
  const room = f.w - STAT_GAP * (cols - 1);
  if (widths.reduce((a, b) => a + b, 0) <= room) return { cols, widths };
  let lo = 0;
  let hi = Math.max(...widths);
  for (let i = 0; i < 20; i++) {
    const mid = (lo + hi) / 2;
    if (widths.reduce((a, w) => a + Math.min(w, mid), 0) > room) hi = mid;
    else lo = mid;
  }
  return { cols, widths: widths.map((w) => Math.min(w, lo)) };
}

function statsBlock(f: Face): Block {
  const { ctx, spec, sz, style } = f;
  const { ink } = style;
  const stats = spec.lead.stats.slice(0, shownStats(spec.lead.stats.length, spec.shape));
  const { cols, widths } = statColumns(f, stats);
  const value = mono(18);
  const label = body(400, 12);
  const valueBox = lineBox(ctx, value, 18 * KICKER_LINE);
  const labelBox = lineBox(ctx, label, 12 * LEAD_LINE);
  const cellH = valueBox.height + labelBox.height;
  const rows = Math.ceil(stats.length / cols);
  const used = widths.reduce((a, b) => a + b, 0);
  const gap = cols === 2 && widths[0]! > used / 2 - 1 ? STAT_GAP : cols > 1 ? Math.max(STAT_GAP, (f.w - used) / (cols - 1)) : 0;
  const starts = widths.map((_, c) => widths.slice(0, c).reduce((a, w) => a + w + gap, 0));
  return {
    before: 0,
    height: 1 + sz.statsPad + rows * cellH + (rows - 1) * ROW_GAP,
    after: 0,
    paint(y) {
      ctx.fillStyle = ink.line;
      ctx.fillRect(f.x, y, f.w, 1);
      stats.forEach((s, i) => {
        const top = y + 1 + sz.statsPad + Math.floor(i / cols) * (cellH + ROW_GAP);
        const w = widths[i % cols]!;
        const x = starts[i % cols]!;
        run(f, clip(f, s.value, w, value), x, top + valueBox.above, value, ink.text);
        run(f, clip(f, s.label, w, label), x, top + valueBox.height + labelBox.above, label, ink.dim);
      });
    },
  };
}

function footBlock(f: Face): Block {
  const foot = footRun(f, f.w);
  return { before: f.sz.footTop, height: foot.height, after: 0, paint: (y) => foot.paint(y, 0) };
}

/** The text's blocks, top to bottom, and where the first one starts: a Story or Post stacks them against the bottom, a Wide (or any card without covers) spreads them between its top and bottom. */
function layoutText(f: Face, names: string[], cardH: number, spread: boolean): { top: number; paint: () => void } {
  const { spec, sz } = f;
  const blocks = [brandBlock(f), ...(spec.showName ? [whoBlock(f)] : []), leadBlock(f, names), statsBlock(f), ...(spec.shape === "square" ? [] : [footBlock(f)])];
  const used = blocks.reduce((a, b) => a + b.before + b.height + b.after, 0);
  const bottom = cardH - 2 - sz.bottom;
  const top = spread ? 2 + sz.top : bottom - used;
  const extra = spread ? Math.max(0, (bottom - top - used) / (blocks.length - 1)) : 0;
  return {
    top,
    paint() {
      f.ctx.textBaseline = "alphabetic";
      f.ctx.direction = f.rtl ? "rtl" : "ltr";
      let y = top;
      blocks.forEach((b) => {
        b.paint(y + b.before);
        y += b.before + b.height + b.after + extra;
      });
    },
  };
}

/** Where the lamp specks may fall: the wall without its fading edge, so none lands on the text. */
export function speckZone(wall: Box, shape: Shape, rtl: boolean): Box {
  if (shape !== "wide") return { ...wall, h: wall.h * 0.7 };
  return { ...wall, x: rtl ? wall.x : wall.x + wall.w * 0.3, w: wall.w * 0.7 };
}

function cornerPath(ctx: CanvasRenderingContext2D, { x, y, w, h }: Box, [tl, tr, br, bl]: [number, number, number, number]) {
  ctx.beginPath();
  ctx.moveTo(x + tl, y);
  ctx.arcTo(x + w, y, x + w, y + h, tr);
  ctx.arcTo(x + w, y + h, x, y + h, br);
  ctx.arcTo(x, y + h, x, y, bl);
  ctx.arcTo(x, y, x + w, y, tl);
  ctx.closePath();
}

const TICK = "\ue182";
const TAB = 18;

function drawTab(ctx: CanvasRenderingContext2D, cover: Box, corner: number, round: number, accent: string) {
  const right = corner === 0 || corner === 2;
  const low = corner >= 2;
  const tab = { x: right ? cover.x + cover.w - TAB : cover.x, y: low ? cover.y + cover.h - TAB : cover.y, w: TAB, h: TAB };
  cornerPath(ctx, tab, right === low ? [round, 0, round, 0] : [0, round, 0, round]);
  ctx.fillStyle = accent;
  ctx.fill();
  ctx.font = "12px Phosphor";
  ctx.fillStyle = tickInk(accent);
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText(TICK, tab.x + TAB / 2, tab.y + TAB / 2);
}

/** Draws the tilted cover wall and fades it towards the text by erasing, so it must run inside `drawFrame`'s `over`, before the ground. */
function drawWall(ctx: CanvasRenderingContext2D, wall: Box, spec: ShareSpec, pics: Array<Picture | null>, style: CardStyle, rtl: boolean) {
  const marks = spec.marks ?? [];
  const { cover, cells } = placeWall({ shape: spec.shape, w: wall.w, h: wall.h, rtl }, pics.map((_, i) => marks.includes(i)));
  const round = Math.min(8, style.radius / 2);
  const accent = style.ink.accent;
  ctx.save();
  ctx.beginPath();
  ctx.rect(wall.x, wall.y, wall.w, wall.h);
  ctx.clip();
  ctx.translate(wall.x + wall.w / 2, wall.y + wall.h / 2);
  ctx.rotate((WALL_TILT * Math.PI) / 180);
  cells.forEach((cell) => {
    const box = { x: cell.x, y: cell.y, w: cover, h: cover * WALL_COVER_RATIO };
    const pic = pics[cell.game];
    ctx.save();
    if (cell.again) ctx.globalAlpha = 0.5;
    ctx.save();
    roundedRect(ctx, box, round);
    ctx.clip();
    if (pic) drawCover(ctx, pic, box);
    ctx.restore();
    if (marks.includes(cell.game)) {
      roundedRect(ctx, { x: box.x + 1.25, y: box.y + 1.25, w: box.w - 2.5, h: box.h - 2.5 }, Math.max(0, round - 1.25));
      ctx.lineWidth = 2.5;
      ctx.strokeStyle = accent;
      ctx.stroke();
      if (cell.tick !== null) drawTab(ctx, box, cell.tick, round, accent);
    }
    ctx.restore();
  });
  ctx.restore();
  ctx.save();
  ctx.globalCompositeOperation = "destination-out";
  ctx.fillStyle = linear(ctx, wall, spec.shape === "wide" ? (rtl ? 90 : 270) : 180, [["rgba(0,0,0,0)", 0], ...WALL_FADE.map(([at, visible]): Stop => [`rgba(0,0,0,${1 - visible})`, at])]);
  ctx.fillRect(wall.x - 2, wall.y - 2, wall.w + 4, wall.h + 4);
  ctx.restore();
}

/** The effect's seed: the same card always draws the same glitter, frost or stars. */
export const decoSeed = (spec: Pick<ShareSpec, "style" | "look" | "shape" | "period">) => seedOf(`${spec.style ?? "night"}|${spec.look}|${spec.shape}|${spec.period}`);

/** Draws the whole card at 1 unit = 1 CSS px of the preview; the caller scales the context. A page set right to left mirrors the text and, on Wide, the wall. */
export function drawShareCard(ctx: CanvasRenderingContext2D, spec: ShareSpec, pics: Array<Picture | null>) {
  const style = cardStyle(spec.style ?? "night");
  const theme = style.looks[spec.look];
  const size = { x: 0, y: 0, ...cardSize(spec.shape) };
  const rtl = document.documentElement.dir === "rtl";
  const sz = SIZING[spec.shape];
  const covers = spec.mosaic.length > 0;
  const w = covers ? sz.w : size.w - 2 * sz.x;
  ctx.textRendering = "geometricPrecision";
  const f: Face = { ctx, spec, style, theme, rtl, x: rtl ? size.w - sz.x - w : sz.x, w, sz };
  const text = layoutText(f, spec.mosaic.map((c) => c.name), size.h, spec.shape === "wide" || !covers);
  const inner = { x: 2, y: 2, w: size.w - 4, h: size.h - 4 };
  const wall: Box | null = !covers ? null : spec.shape === "wide" ? { ...inner, x: rtl ? inner.x : inner.x + inner.w - WALL_WIDE_WIDTH, w: WALL_WIDE_WIDTH } : { ...inner, h: text.top - inner.y };
  const live = wall && wall.h > 0 ? wall : null;
  drawFrame(ctx, size, theme, style.radius, () => live && drawWall(ctx, live, spec, pics, style, rtl));
  ctx.save();
  roundedRect(ctx, size, style.radius);
  ctx.clip();
  drawDeco(ctx, style.deco, live ? speckZone(live, spec.shape, rtl) : inner, Math.max(0, style.radius - 2), decoSeed(spec));
  ctx.restore();
  text.paint();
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
