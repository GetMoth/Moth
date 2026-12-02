import { describe, expect, it } from "vitest";
import { fixtureApi } from "../../../api/fixture";
import type { FirstRunView } from "../../../bindings/FirstRunView";
import type { RenderDeps } from "../../rewind/share/canvas";
import { drawFirstRunCard, identityHeight, layoutRegions, renderFirstRunImage, statsLayout } from "./card";
import { FIRST_RUN_SIZES, MOSAIC_COVERS, firstRunShareSpec, ownCovers } from "./spec";

const scene = async (name: string): Promise<FirstRunView> => {
  const search = `?firstrun=${name}`;
  const real = window.location;
  Object.defineProperty(window, "location", { value: { ...real, search }, configurable: true });
  try {
    return await fixtureApi().getFirstRunView();
  } finally {
    Object.defineProperty(window, "location", { value: real, configurable: true });
  }
};

const who = { name: "Mira", handle: "mira.plays" };

function recording() {
  const texts: string[] = [];
  const ctx = new Proxy({} as Record<string, unknown>, {
    get: (t, k: string) => {
      if (k === "measureText") return (s: string) => ({ width: s.length * 8 });
      if (k === "createLinearGradient" || k === "createRadialGradient") return () => ({ addColorStop() {} });
      if (k === "fillText") return (s: string) => texts.push(s);
      return k in t ? t[k] : () => {};
    },
    set: (t, k: string, v) => {
      t[k] = v;
      return true;
    },
  });
  return { ctx: ctx as unknown as CanvasRenderingContext2D, texts };
}

describe("first-run share spec", () => {
  it("takes its numbers from the view's share stats for each shape, four portrait and three landscape", async () => {
    const view = await scene("usual");
    const portrait = firstRunShareSpec(view, who, "portrait", true)!;
    const landscape = firstRunShareSpec(view, who, "landscape", true)!;
    expect(portrait.kind).toBe("firstrun");
    expect(portrait.stats).toEqual(view.reveal!.share.portrait);
    expect(landscape.stats).toEqual(view.reveal!.share.landscape);
    expect(portrait.stats.length).toBeLessThanOrEqual(4);
    expect(landscape.stats.length).toBeLessThanOrEqual(3);
    expect(portrait.bigNumber).toBe("1,250");
    expect(portrait.bigUnit).toBe("games");
  });

  it("uses only covers from the person's own view: the lit game first, never more than nine", async () => {
    for (const name of ["usual", "huge", "tiny"]) {
      const view = await scene(name);
      const own = new Set([...(view.lighting?.covers ?? []).map((c) => c.appid), view.reveal!.lit!.appid]);
      const covers = ownCovers(view);
      expect(covers.length).toBeGreaterThan(0);
      expect(covers.length).toBeLessThanOrEqual(MOSAIC_COVERS);
      expect(covers[0]!.appid).toBe(view.reveal!.lit!.appid);
      for (const c of covers) expect(own.has(c.appid)).toBe(true);
      expect(new Set(covers.map((c) => c.appid)).size).toBe(covers.length);
    }
  });

  it("builds nothing when the view has no reveal", async () => {
    const view = await scene("no_stores");
    expect(firstRunShareSpec(view, who, "portrait", true)).toBeNull();
  });
});

describe("first-run share card", () => {
  it("draws the name and handle when shown and neither when Show my name is off", async () => {
    const view = await scene("usual");
    const on = recording();
    drawFirstRunCard(on.ctx, firstRunShareSpec(view, who, "portrait", true)!, []);
    expect(on.texts).toContain("Mira");
    expect(on.texts).toContain("@mira.plays");
    expect(on.texts).toContain("1,250");
    const off = recording();
    drawFirstRunCard(off.ctx, firstRunShareSpec(view, who, "portrait", false)!, []);
    expect(off.texts).not.toContain("Mira");
    expect(off.texts.some((t) => t.includes("mira.plays"))).toBe(false);
    expect(off.texts).toContain("1,250");
    expect(identityHeight(firstRunShareSpec(view, who, "portrait", false)!)).toBe(0);
  });

  it("draws every stat the shape carries and the moth word", async () => {
    const view = await scene("usual");
    const spec = firstRunShareSpec(view, who, "landscape", true)!;
    const { ctx, texts } = recording();
    drawFirstRunCard(ctx, spec, []);
    for (const s of spec.stats) {
      expect(texts).toContain(s.value);
      expect(texts).toContain(s.label);
    }
    expect(texts).toContain("moth");
  });

  it("is exactly 1080 x 1350 portrait and 1920 x 1080 landscape", async () => {
    const view = await scene("usual");
    for (const [shape, w, h] of [["portrait", 1080, 1350], ["landscape", 1920, 1080]] as const) {
      const made: Array<[number, number]> = [];
      const ctx = new Proxy({} as Record<string, unknown>, {
        get: (t, k: string) => (k === "measureText" ? (s: string) => ({ width: s.length * 8 }) : k === "createLinearGradient" || k === "createRadialGradient" ? () => ({ addColorStop() {} }) : k in t ? t[k] : () => {}),
        set: (t, k: string, v) => {
          t[k] = v;
          return true;
        },
      });
      const canvas = { getContext: () => ctx, toBlob: (cb: (b: Blob | null) => void) => cb(new Blob(["png"])) };
      const deps: RenderDeps = {
        fontsReady: () => Promise.resolve(),
        makeCanvas: (cw, ch) => {
          made.push([cw, ch]);
          return canvas as unknown as HTMLCanvasElement;
        },
        load: () => Promise.resolve(null),
      };
      const blob = await renderFirstRunImage(firstRunShareSpec(view, who, shape, true)!, deps);
      expect(blob.size).toBeGreaterThan(0);
      expect(made).toEqual([[w, h]]);
      expect(FIRST_RUN_SIZES[shape].png).toEqual({ w, h });
    }
  });

  it("puts the covers beside the text on landscape and above it on portrait, and keeps the layout inside the card", async () => {
    const view = await scene("usual");
    const inner = { x: 2, y: 2, w: 356, h: 446 };
    const p = layoutRegions(firstRunShareSpec(view, who, "portrait", true)!, inner);
    expect(p.mosaic!.y + p.mosaic!.h).toBeCloseTo(p.text.y);
    const l = layoutRegions(firstRunShareSpec(view, who, "landscape", true)!, { x: 2, y: 2, w: 636, h: 356 });
    expect(l.mosaic!.x).toBeCloseTo(l.text.x + l.text.w);
    expect(statsLayout(4, 316, "portrait")).toMatchObject({ cols: 2 });
    expect(statsLayout(3, 316, "landscape")).toMatchObject({ cols: 3 });
    expect(statsLayout(0, 316, "portrait").height).toBe(0);
  });
});
