import { describe, expect, it } from "vitest";
import { ADDRESS, ShareRenderError, arrangeMosaic, drawShareCard, layoutLead, mosaicCells, renderShareImage, splitInner, textNeeds, type RenderDeps, type ShareSpec } from "./canvas";
import { cardSize } from "./draw";
import { SHAPE_SPECS, leadSize } from "./theme";

const texts = (calls: Array<[string, ...unknown[]]>) => calls.map((c) => String(c[0]));

const lead = { key: "hours", label: "Hours", kicker: "hours played", big: "552", sub: "across 17 games", stats: [{ value: "17", label: "games" }], footer: "The Marathoner" };
const spec = (over: Partial<ShareSpec> = {}): ShareSpec => ({ name: "Mira", handle: "mira.plays", showName: true, period: "2026", lead, look: "dusk", shape: "story", mosaic: [], ...over });

function fakeContext() {
  const fonts: string[] = [];
  const ctx = new Proxy({} as Record<string, unknown>, {
    get: (t, k: string) => {
      if (k === "measureText") return (s: string) => ({ width: s.length * 8 });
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
  function recording() {
    const calls: Array<[string, ...unknown[]]> = [];
    const ctx = new Proxy({} as Record<string, unknown>, {
      get: (t, k: string) => {
        if (k === "measureText") return (s: string) => ({ width: s.length * 8 });
        if (k === "createLinearGradient" || k === "createRadialGradient") return () => ({ addColorStop() {} });
        if (k === "fillText") return (...a: [string, ...unknown[]]) => calls.push(a);
        return k in t ? t[k] : () => {};
      },
      set: (t, k: string, v) => {
        t[k] = v;
        return true;
      },
    });
    return { ctx: ctx as unknown as CanvasRenderingContext2D, calls };
  }

  it("lead the card: the name is the first text under the head, then the handle", () => {
    const { ctx, calls } = recording();
    drawShareCard(ctx, spec(), []);
    const all = texts(calls);
    expect(all.indexOf("Mira")).toBeGreaterThan(all.indexOf(ADDRESS));
    expect(all.indexOf("Mira")).toBeLessThan(all.indexOf("hours played"));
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
  it("is per lead kind, smaller for hours on Wide", () => {
    expect(leadSize("hours", "square", false)).toBe(64);
    expect(leadSize("finished", "wide", false)).toBe(56);
    expect(leadSize("game", "wide", false)).toBe(30);
    expect(leadSize("type", "story", false)).toBe(34);
    expect(leadSize("unknown", "story", false)).toBe(64);
  });

  it("scales .62x on narrow screens only on Post; Wide shrinks as a whole instead", () => {
    expect(leadSize("hours", "square", true)).toBe(Math.round(64 * 0.62));
    expect(leadSize("hours", "wide", true)).toBe(56);
    expect(leadSize("hours", "story", true)).toBe(64);
  });

  it("is what the card's lead is laid out with", () => {
    const { ctx, fonts } = fakeContext();
    const lay = layoutLead(ctx, { x: 0, y: 0, w: 300, h: 500 }, spec());
    expect(lay.size).toBe(64);
    expect(fonts.at(-1)).toContain("600 64px");
    expect(lay.lines).toEqual(["552"]);
    expect(lay.height).toBeCloseTo(16 + 6 + 64 * 0.95 + 6 + 16);
  });
});

describe("splitInner", () => {
  const inner = { x: 2, y: 2, w: 100, h: 200 };
  it("gives the text everything without a mosaic", () => {
    expect(splitInner(inner, "story", false)).toEqual({ mosaic: null, text: inner });
  });
  it("puts the mosaic on top for Story and Square", () => {
    const { mosaic, text } = splitInner(inner, "story", true);
    expect(mosaic).toEqual({ ...inner, h: 200 * SHAPE_SPECS.story.mosaic });
    expect(text.y).toBeCloseTo(2 + 200 * SHAPE_SPECS.story.mosaic);
    expect(text.h).toBeCloseTo(200 * (1 - SHAPE_SPECS.story.mosaic));
  });
  it("puts the mosaic on the right for Wide", () => {
    const { mosaic, text } = splitInner(inner, "wide", true);
    expect(mosaic?.w).toBeCloseTo(46);
    expect(mosaic?.x).toBeCloseTo(56);
    expect(text.w).toBeCloseTo(54);
  });
  it("gives up mosaic height on Story so the text, footer included, fits", () => {
    const { mosaic, text } = splitInner(inner, "story", true, 180);
    expect(text.h).toBe(180);
    expect(mosaic?.h).toBe(20);
  });
});

describe("the footer", () => {
  it("stays on a Story card with a name, a handle and six stats", () => {
    const calls: Array<[string, number, number]> = [];
    const { ctx } = fakeContext();
    const rec = new Proxy(ctx as unknown as Record<string, unknown>, {
      get: (t, k: string) => (k === "fillText" ? (s: string, x: number, y: number) => calls.push([s, x, y]) : t[k]),
    }) as unknown as CanvasRenderingContext2D;
    const six = { ...lead, stats: Array.from({ length: 6 }, (_, i) => ({ value: String(i), label: `s${i}` })) };
    drawShareCard(rec, spec({ lead: six, mosaic: Array.from({ length: 9 }, (_, i) => ({ appid: String(i), name: `G${i}` })) }), []);
    const foot = calls.find(([s]) => s === "The Marathoner")!;
    expect(foot[2] + 16).toBeLessThanOrEqual(cardSize("story").h - 2);
    expect(textNeeds(rec, { x: 2, y: 2, w: 296, h: 500 }, spec({ lead: six }))).toBeGreaterThan(300);
  });
});

describe("finished covers", () => {
  const covers = Array.from({ length: 9 }, (_, i) => ({ appid: `a${i}`, name: `G${i}` }));
  it("move into the middle row the shape shows best, and are the slots marked", () => {
    const story = arrangeMosaic(covers, ["a7", "a8"], "story");
    expect(story.marks).toEqual([3, 5]);
    expect([story.covers[4]!.appid, story.covers[3]!.appid, story.covers[5]!.appid]).toEqual(["a0", "a7", "a8"]);
    const wide = arrangeMosaic(covers, ["a7", "a8"], "wide");
    expect(wide.marks).toEqual([3, 5]);
    expect([wide.covers[4]!.appid, wide.covers[5]!.appid]).toEqual(["a0", "a7"]);
    expect(arrangeMosaic(covers, ["a1", "a2", "a5", "a6"], "story").marks).toHaveLength(4);
    expect(new Set(wide.covers.map((c) => c.appid)).size).toBe(9);
  });
  it("put the most played game in the middle when nothing was finished", () => {
    const { covers: arranged, marks } = arrangeMosaic(covers, [], "story");
    expect(marks).toEqual([]);
    expect(arranged[4]!.appid).toBe("a0");
    expect(new Set(arranged.map((c) => c.appid)).size).toBe(9);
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
