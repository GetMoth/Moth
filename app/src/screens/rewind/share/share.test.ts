import { afterEach, describe, expect, it, vi } from "vitest";
import { setCoverUrls } from "../../../components/coverImage";
import { renderShareImage, type RenderDeps, type ShareSpec } from "./canvas";
import { coverCandidates } from "./covers";
import { leadSize } from "./theme";

afterEach(() => setCoverUrls({}));

const lead = { key: "hours", label: "Hours", kicker: "hours played", big: "552", sub: "across 17 games", stats: [{ value: "17", label: "games" }], footer: "The Marathoner" };

describe("cover sources for the share canvas", () => {
  it("never offers a CDN address", () => {
    setCoverUrls({ "1": "https://cdn.example/1.jpg", "2": "art://localhost/2_cover.jpg?v=1", "3": "http://art.localhost/3_cover.jpg" });
    const none = coverCandidates({ appid: "1", name: "Hades" });
    expect(none).toHaveLength(1);
    expect(none[0]).toMatch(/^data:image\/svg\+xml/);
    expect(coverCandidates({ appid: "2", name: "Dave" })[0]).toBe("art://localhost/2_cover.jpg?v=1");
    expect(coverCandidates({ appid: "3", name: "Tunic" })[0]).toBe("http://art.localhost/3_cover.jpg");
    expect(coverCandidates({ appid: "9", name: "Unknown" })).toHaveLength(1);
  });

  it("draws the placeholder for uncached covers and the PNG is Story sized", async () => {
    setCoverUrls({ "1": "https://cdn.example/1.jpg" });
    const asked: string[] = [];
    const draws = vi.fn();
    const ctx = new Proxy({}, { get: (_t, k) => (k === "drawImage" ? draws : k === "measureText" ? (s: string) => ({ width: s.length * 8 }) : k === "createLinearGradient" || k === "createRadialGradient" ? () => ({ addColorStop() {} }) : () => {}), set: () => true });
    const canvas = { width: 0, height: 0, getContext: () => ctx, toBlob: (cb: BlobCallback) => cb(new Blob([], { type: "image/png" })) } as unknown as HTMLCanvasElement;
    const deps: RenderDeps = {
      fontsReady: () => Promise.resolve(),
      makeCanvas: (w, h) => Object.assign(canvas, { width: w, height: h }),
      load: (url) => {
        asked.push(url);
        return Promise.resolve({ source: {} as CanvasImageSource, width: 600, height: 900 });
      },
    };
    const spec: ShareSpec = { name: "Mira", handle: "mira.plays", showName: true, period: "2026", lead, look: "dusk", shape: "story", mosaic: [{ appid: "1", name: "Hades" }] };
    const blob = await renderShareImage(spec, deps);
    expect(blob.type).toBe("image/png");
    expect(asked.every((u) => !u.startsWith("http"))).toBe(true);
    expect(asked[0]).toMatch(/^data:image\/svg\+xml/);
    expect(draws).toHaveBeenCalled();
    expect([canvas.width, canvas.height]).toEqual([1080, 1920]);
  });

  it.each([
    ["story", 1080, 1920],
    ["square", 1080, 1080],
    ["wide", 1200, 630],
  ] as const)("saves %s at %i x %i", async (shape, w, h) => {
    const ctx = new Proxy({}, { get: (_t, k) => (k === "measureText" ? (s: string) => ({ width: s.length * 8 }) : k === "createLinearGradient" || k === "createRadialGradient" ? () => ({ addColorStop() {} }) : () => {}), set: () => true });
    const canvas = { width: 0, height: 0, getContext: () => ctx, toBlob: (cb: BlobCallback) => cb(new Blob([], { type: "image/png" })) } as unknown as HTMLCanvasElement;
    const deps: RenderDeps = { fontsReady: () => Promise.resolve(), makeCanvas: (cw, ch) => Object.assign(canvas, { width: cw, height: ch }), load: () => Promise.reject(new Error("none")) };
    await renderShareImage({ name: "Mira", handle: "mira.plays", showName: true, period: "2026", lead, look: "dusk", shape, mosaic: [] }, deps);
    expect([canvas.width, canvas.height]).toEqual([w, h]);
  });
});

describe("lead sizes", () => {
  it("follow the handoff", () => {
    expect(leadSize("hours", "story", false)).toBe(64);
    expect(leadSize("hours", "wide", false)).toBe(56);
    expect(leadSize("game", "square", false)).toBe(30);
    expect(leadSize("type", "square", true)).toBe(21);
    expect(leadSize("hours", "story", true)).toBe(64);
    expect(leadSize("title", "story", false)).toBe(30);
    expect(leadSize("days", "story", false)).toBe(64);
  });
});
