import { describe, expect, it } from "vitest";
import { ADDRESS, ShareRenderError, drawShareCard, mosaicCells, renderShareImage, type RenderDeps, type ShareSpec } from "./canvas";
import { cardSize } from "./draw";
import { placeWall } from "./wall";

const texts = (calls: Array<[string, ...unknown[]]>) => calls.map((c) => String(c[0]));

const lead = { key: "hours", label: "Hours", kicker: "hours played", big: "552", sub: "across 17 games", stats: [{ value: "17", label: "games" }], footer: "The Marathoner" };
const spec = (over: Partial<ShareSpec> = {}): ShareSpec => ({ name: "Mira", handle: "mira.plays", showName: true, period: "2026", lead, look: "dusk", shape: "story", mosaic: [], ...over });

function fakeContext() {
  const fonts: string[] = [];
  const ctx = new Proxy({} as Record<string, unknown>, {
    get: (t, k: string) => {
      if (k === "measureText") return (s: string) => ({ width: s.length * 8, fontBoundingBoxAscent: 10, fontBoundingBoxDescent: 3 });
      if (k === "createLinearGradient" || k === "createRadialGradient") return () => ({ addColorStop() {} });
      return k in t ? t[k] : () => {};
    },
    set: (t, k: string, v) => {
      if (k === "font") fonts.push(String(v));
      t[k] = v;
      return true;
    },
  });
  return { ctx: ctx as unknown as CanvasRenderingContext2D, fonts };
}

function recording() {
  const calls: Array<[string, ...unknown[]]> = [];
  const fonts: string[] = [];
  const ctx = new Proxy({} as Record<string, unknown>, {
    get: (t, k: string) => {
      if (k === "measureText") return (s: string) => ({ width: s.length * 8, fontBoundingBoxAscent: 10, fontBoundingBoxDescent: 3 });
      if (k === "createLinearGradient" || k === "createRadialGradient") return () => ({ addColorStop() {} });
      if (k === "fillText") return (...a: [string, ...unknown[]]) => calls.push(a);
      return k in t ? t[k] : () => {};
    },
    set: (t, k: string, v) => {
      if (k === "font") fonts.push(String(v));
      t[k] = v;
      return true;
    },
  });
  return { ctx: ctx as unknown as CanvasRenderingContext2D, calls, fonts };
}

const deps = (canvas: object): RenderDeps => ({
  fontsReady: () => Promise.resolve(),
  makeCanvas: () => canvas as HTMLCanvasElement,
  load: () => Promise.resolve({ source: {} as CanvasImageSource, width: 10, height: 15 }),
});

describe("card sizes", () => {
  it("follow each shape's width and ratio", () => {
    expect(cardSize("story")).toEqual({ w: 300, h: 300 / (9 / 16) });
    expect(cardSize("square")).toEqual({ w: 420, h: 420 });
    expect(cardSize("wide").w).toBe(580);
    expect(cardSize("wide").h).toBeCloseTo((580 * 630) / 1200);
  });
});

describe("name and handle", () => {
  it("lead the card: the name is the first text under the head, then the handle", () => {
    const { ctx, calls } = recording();
    drawShareCard(ctx, spec(), []);
    const all = texts(calls);
    expect(all.indexOf("Mira")).toBeGreaterThan(all.indexOf(ADDRESS));
    expect(all.indexOf("Mira")).toBeLessThan(all.indexOf("552"));
    expect(all[all.indexOf("Mira") + 1]).toBe("@mira.plays");
    expect(all).toContain("2026");
  });

  it("are not drawn at all when Show my name is off", () => {
    const { ctx, calls } = recording();
    drawShareCard(ctx, spec({ showName: false }), []);
    const all = texts(calls).join("|");
    expect(all).not.toContain("Mira");
    expect(all).not.toContain("mira.plays");
    expect(all).toContain("552");
  });

  it("skips the handle line when there is no account", () => {
    const { ctx, calls } = recording();
    drawShareCard(ctx, spec({ handle: null }), []);
    expect(texts(calls).some((t) => t.startsWith("@"))).toBe(false);
  });
});

describe("lead size", () => {
  it("draws a number lead at the full size of its shape", () => {
    const { ctx, fonts } = recording();
    drawShareCard(ctx, spec({ shape: "square" }), []);
    expect(fonts.some((f) => f.startsWith("600 74px Unbounded"))).toBe(true);
    expect(fonts.some((f) => f.startsWith("600 84px"))).toBe(false);
  });

  it("sizes a text lead by the length of its headline", () => {
    const fonts: string[][] = [];
    ["Hades", "A long game name here", "A very long game name that keeps going on and on"].forEach((big) => {
      const r = recording();
      drawShareCard(r.ctx, spec({ lead: { ...lead, key: "game", big } }), []);
      fonts.push(r.fonts);
    });
    ["32", "26", "21"].forEach((px, i) => expect(fonts[i]!.some((f) => f.startsWith(`600 ${px}px Unbounded`))).toBe(true));
  });
});

describe("the wall", () => {
  const geo = { shape: "story", w: 296, h: 330, rtl: false } as const;
  it("gives every game a visible cell and the finished ones the most visible", () => {
    const { cells } = placeWall(geo, [false, false, true, false, true]);
    expect(new Set(cells.map((c) => c.game))).toEqual(new Set([0, 1, 2, 3, 4]));
    expect(cells.slice(0, 2).map((c) => c.game).sort()).toEqual([2, 4]);
    expect(cells.filter((c) => c.again).every((c) => cells.findIndex((o) => o.game === c.game) < cells.indexOf(c))).toBe(true);
  });
  it("finds a corner for the tick of each finished game", () => {
    const { cells } = placeWall(geo, [true, true, true]);
    [0, 1, 2].forEach((g) => expect(cells.some((c) => c.game === g && c.tick !== null && !c.again)).toBe(true));
  });
});

describe("a long name and handle", () => {
  it("keep the card inside its text box", () => {
    const { ctx, calls } = recording();
    drawShareCard(ctx, spec({ name: "A Very Long Display Name That Goes On", handle: "an.equally.long.handle.name" }), []);
    const name = calls.find((c) => String(c[0]).startsWith("A Very"))!;
    expect(String(name[0]).length * 8).toBeLessThanOrEqual(260);
    expect(texts(calls).some((s) => s.startsWith("@"))).toBe(false);
  });
  it("show the handle whole when both fit", () => {
    const { ctx, calls } = recording();
    drawShareCard(ctx, spec(), []);
    expect(texts(calls)).toContain("@mira.plays");
  });
});

describe("mosaic placement", () => {
  const region = { x: 0, y: 0, w: 100, h: 100 };
  it("lays covers three to a row, 2:3, with 8 unit gaps", () => {
    const cells = mosaicCells(region, 5);
    const cell = (140 - 16) / 3;
    expect(cells).toHaveLength(5);
    expect(cells[0]).toMatchObject({ x: -70, w: cell, h: cell * 1.5 });
    expect(cells[1]!.x).toBeCloseTo(-70 + cell + 8);
    expect(cells[3]!.x).toBe(cells[0]!.x);
    expect(cells[3]!.y).toBeCloseTo(cells[0]!.y + cell * 1.5 + 8);
  });
  it("centres the grid vertically", () => {
    const cells = mosaicCells(region, 9);
    const last = cells[8]!;
    expect(cells[0]!.y + last.y + last.h).toBeCloseTo(0);
  });
  it("is empty without covers", () => {
    expect(mosaicCells(region, 0)).toEqual([]);
  });
});

describe("render errors", () => {
  it("reports a missing 2D context as canvas", async () => {
    const err = await renderShareImage(spec(), deps({ getContext: () => null })).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(ShareRenderError);
    expect((err as ShareRenderError).reason).toBe("canvas");
  });
  it("reports a failed PNG encode as encode", async () => {
    const { ctx } = fakeContext();
    const canvas = { getContext: () => ctx, toBlob: (cb: BlobCallback) => cb(null) };
    const err = await renderShareImage(spec(), deps(canvas)).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(ShareRenderError);
    expect((err as ShareRenderError).reason).toBe("encode");
  });
});
