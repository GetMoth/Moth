import { describe, expect, it } from "vitest";
import { decoSeed, drawShareCard, type ShareSpec } from "./canvas";
import { drawDeco, seeded, seedOf } from "./deco";
import { CARD_STYLES, cardStyle } from "./theme";

const lead = { key: "hours", label: "Hours", kicker: "hours played", big: "52", sub: "across 9 games", footer: "Moth followed 52h.", stats: [{ value: "9", label: "games" }] };
const spec = (style?: string): ShareSpec => ({ name: "Mira", handle: "mira.plays", showName: true, period: "August 2026", lead, look: "dusk", shape: "story", mosaic: [], style });

/** A context that records calls, enough to run the drawing code without a real canvas. */
function recorder() {
  const calls: string[] = [];
  const grad = { addColorStop: () => {} };
  const ctx = new Proxy({} as Record<string, unknown>, {
    get: (t, k: string) => {
      if (k in t) return t[k];
      if (k === "measureText") return (s: string) => ({ width: s.length * 8 });
      if (k.startsWith("create")) return () => grad;
      return (...args: unknown[]) => {
        calls.push(k);
        return args;
      };
    },
    set: (t, k: string, v) => {
      t[k] = v;
      return true;
    },
  });
  return { ctx: ctx as unknown as CanvasRenderingContext2D, calls };
}

describe("share card styles", () => {
  it("falls back to Night's card for a theme without one", () => {
    expect(cardStyle("no-such-theme")).toBe(CARD_STYLES.night);
  });

  it("gives Night three looks, ink and the lamp effect", () => {
    const style = CARD_STYLES.night!;
    expect(Object.keys(style.looks).sort()).toEqual(["aurora", "dusk", "ember"]);
    expect(style.ink.text).toMatch(/^#/);
    expect(style.deco).toBe("lamp");
  });

  it("seeds the effect from what the preview also knows, so the two match", () => {
    const s = spec("night");
    expect(decoSeed(s)).toBe(decoSeed({ style: "night", look: s.look, shape: s.shape, period: s.period }));
    expect(decoSeed(s)).not.toBe(decoSeed({ ...s, style: "other" }));
    const a = seeded(seedOf("x"));
    const b = seeded(seedOf("x"));
    expect([a(), a(), a()]).toEqual([b(), b(), b()]);
  });

  it("draws Night's lamp specks the same way every time", () => {
    const first = recorder();
    drawDeco(first.ctx, "lamp", { x: 2, y: 2, w: 296, h: 528 }, 0, 7);
    const again = recorder();
    drawDeco(again.ctx, "lamp", { x: 2, y: 2, w: 296, h: 528 }, 0, 7);
    expect(first.calls).toContain("fillRect");
    expect(first.calls).toEqual(again.calls);
  });

  it.each(Object.keys(CARD_STYLES))("draws the %s card with its effect", (id) => {
    const { ctx, calls } = recorder();
    drawShareCard(ctx, spec(id), []);
    expect(calls).toContain("fillText");
    expect(calls.length).toBeGreaterThan(40);
  });
});
