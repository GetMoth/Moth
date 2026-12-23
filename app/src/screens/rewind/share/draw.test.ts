import { describe, expect, it } from "vitest";
import { drawShareCard, type ShareSpec } from "./canvas";
import { fitText, wrapText } from "./draw";

const measure = (s: string) => ({ width: [...s].length * 8, fontBoundingBoxAscent: 10, fontBoundingBoxDescent: 3 });
const ctx = { measureText: measure } as unknown as CanvasRenderingContext2D;
const width = (s: string) => measure(s).width;

describe("wrapText", () => {
  it("breaks an over-wide word by code point", () => {
    const lines = wrapText(ctx, "x".repeat(40), 80, 10);
    expect(lines.length).toBe(4);
    lines.forEach((l) => expect(width(l)).toBeLessThanOrEqual(80));
  });

  it("wraps text without spaces and never splits a surrogate pair", () => {
    const text = "\u{1F989}".repeat(15) + "ゲーム".repeat(10);
    const lines = wrapText(ctx, text, 80, 10);
    expect(lines.join("")).toBe(text);
    lines.forEach((l) => {
      expect(width(l)).toBeLessThanOrEqual(80);
      expect(l).not.toMatch(/[\ud800-\udbff]$/);
    });
  });

  it("ellipsises the last line when text is left over and keeps it inside the box", () => {
    const lines = wrapText(ctx, "word ".repeat(60), 80, 3);
    expect(lines).toHaveLength(3);
    expect(lines[2]!.endsWith("…")).toBe(true);
    lines.forEach((l) => expect(width(l)).toBeLessThanOrEqual(80));
  });

  it("leaves short text alone", () => {
    expect(wrapText(ctx, "a b", 80, 3)).toEqual(["a b"]);
  });
});

describe("fitText", () => {
  it("cuts by code point with an ellipsis", () => {
    const out = fitText(ctx, "\u{1F989}".repeat(30), 80);
    expect(width(out)).toBeLessThanOrEqual(80);
    expect(out.endsWith("…")).toBe(true);
    expect(fitText(ctx, "short", 80)).toBe("short");
  });
});

describe("share card text stays inside the box", () => {
  it("draws no line wider than its box", () => {
    const long = "w".repeat(200);
    const drawn: Array<{ text: string; max: number | undefined }> = [];
    const canvas = new Proxy({} as Record<string, unknown>, {
      get: (t, k: string) => {
        if (k === "measureText") return measure;
        if (k === "fillText") return (text: string, _x: number, _y: number, max?: number) => drawn.push({ text, max });
        if (k === "createLinearGradient" || k === "createRadialGradient") return () => ({ addColorStop() {} });
        return k in t ? t[k] : () => {};
      },
      set: (t, k: string, v) => ((t[k] = v), true),
    }) as unknown as CanvasRenderingContext2D;
    const lead = { key: "hours", label: "Hours", kicker: long, big: "552", sub: long, stats: [{ value: long, label: long }], footer: long };
    const spec = { name: "Mira", handle: "m", showName: true, period: "2026", lead, look: "dusk", shape: "story", mosaic: [] } as unknown as ShareSpec;
    drawShareCard(canvas, spec, []);
    const body = drawn.filter((d) => d.text.length > 20 || d.text.endsWith("…"));
    expect(body.length).toBeGreaterThan(5);
    body.forEach((d) => expect(width(d.text)).toBeLessThanOrEqual(300 - 44));
  });
});
