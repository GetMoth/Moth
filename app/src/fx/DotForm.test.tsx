import { act, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DotForm } from "./DotForm";
import { colourFor } from "./dotMotion";

type IOCb = (e: Array<{ isIntersecting: boolean }>) => void;
let io: Array<{ cb: IOCb }> = [];
const calls: Record<string, number> = {};

const ctx = new Proxy({}, {
  get: (_, k: string) => {
    if (k === "createRadialGradient") return () => ({ addColorStop: () => undefined });
    if (k === "measureText") return () => ({ width: 100 });
    if (k === "getImageData") return (_x: number, _y: number, w: number, h: number) => ({ data: new Uint8ClampedArray(w * h * 4).fill(255) });
    return () => void (calls[k] = (calls[k] ?? 0) + 1);
  },
  set: () => true,
});

const setTier = (t?: string) => (t ? (document.documentElement.dataset.perf = t) : delete document.documentElement.dataset.perf);
const drawn = () => calls.drawImage ?? 0;

function mount(props: Parameters<typeof DotForm>[0] = {}) {
  const view = render(
    <div>
      <DotForm gap={6} {...props} />
    </div>,
  );
  return view;
}

beforeEach(() => {
  io = [];
  for (const k of Object.keys(calls)) delete calls[k];
  vi.stubGlobal("matchMedia", (q: string) => ({ matches: false, media: q, addEventListener: () => undefined, removeEventListener: () => undefined }));
  vi.stubGlobal("IntersectionObserver", class { constructor(public cb: IOCb) { io.push(this); } observe() {} disconnect() {} });
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  vi.stubGlobal("Path2D", class {});
  vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockReturnValue(120);
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(120);
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(ctx as unknown as CanvasRenderingContext2D);
});

afterEach(() => {
  setTier();
  delete document.documentElement.dataset.motion;
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("DotForm", () => {
  it("mounts a labelled canvas and animates in full: one observer, a click handler", () => {
    const { container } = mount();
    const cv = container.querySelector("canvas[data-fx='dotform']") as HTMLCanvasElement;
    expect(cv).toHaveAttribute("role", "img");
    expect(cv).toHaveAttribute("aria-label", "Moth mark made of moths");
    expect(io).toHaveLength(1);
    expect(cv.onclick).toBeTypeOf("function");
    expect(() => act(() => void cv.dispatchEvent(new MouseEvent("click")))).not.toThrow();
  });

  it("lite effects draw the assembled mark once, with no loop or observer", () => {
    setTier("lite");
    const raf = vi.spyOn(window, "requestAnimationFrame");
    const { container } = mount({ label: "Mark" });
    expect(io).toHaveLength(0);
    expect(raf).not.toHaveBeenCalled();
    expect(drawn()).toBeGreaterThan(0);
    expect((container.querySelector("canvas") as HTMLCanvasElement).onclick).toBeNull();
    expect(container.querySelector("canvas")).toHaveAttribute("aria-label", "Mark");
  });

  it("on a Deck battery (data-power) the assembled mark is drawn once, like lite", () => {
    document.documentElement.dataset.power = "battery";
    const raf = vi.spyOn(window, "requestAnimationFrame");
    const { container } = mount();
    delete document.documentElement.dataset.power;
    expect(io).toHaveLength(0);
    expect(raf).not.toHaveBeenCalled();
    expect(drawn()).toBeGreaterThan(0);
    expect((container.querySelector("canvas") as HTMLCanvasElement).onclick).toBeNull();
  });

  it("reduced motion is static too, and the thinner tiers keep fewer dots", () => {
    document.documentElement.dataset.motion = "reduce";
    mount();
    const all = drawn();
    expect(io).toHaveLength(0);
    delete document.documentElement.dataset.motion;
    for (const k of Object.keys(calls)) delete calls[k];
    setTier("lite");
    mount();
    expect(all).toBeGreaterThan(0);
    expect(drawn()).toBeLessThan(all);
    expect(drawn()).toBeGreaterThan(all / 3);
  });

  it("balanced thins the dots but keeps animating", () => {
    setTier("balanced");
    mount();
    expect(io).toHaveLength(1);
  });

  it("forms text once the font has loaded", async () => {
    Object.defineProperty(document, "fonts", { configurable: true, value: { load: () => Promise.resolve() } });
    document.documentElement.dataset.motion = "reduce";
    mount({ text: "2026", gap: 4 });
    await act(async () => {
      await Promise.resolve();
    });
    expect(drawn()).toBeGreaterThan(0);
    Reflect.deleteProperty(document, "fonts");
  });

  it("tolerates a missing 2d context", () => {
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
    expect(() => mount().unmount()).not.toThrow();
  });

  it("stops its loop on unmount", () => {
    const cancel = vi.spyOn(window, "cancelAnimationFrame");
    vi.spyOn(window, "requestAnimationFrame").mockReturnValue(7);
    const view = mount();
    act(() => io[0]!.cb([{ isIntersecting: true }]));
    view.unmount();
    expect(cancel).toHaveBeenCalledWith(7);
  });
});

describe("colourFor", () => {
  it("spec runs from light amber at the top to ember at the bottom", () => {
    const c = colourFor({ spec: true });
    expect(c(0)).toEqual([255, 208, 140]);
    expect(c(1)[0]).toBeLessThan(255);
    expect(c(1)[2]).toBeLessThan(50);
  });

  it("colors interpolate by height, and text is flat cream even with spec", () => {
    const c = colourFor({ colors: ["#000000", "#ffffff"] });
    expect(c(0)).toEqual([0, 0, 0]);
    expect(c(0.5)).toEqual([128, 128, 128]);
    expect(c(1)).toEqual([255, 255, 255]);
    expect(colourFor({ spec: true, text: "x" })(0.7)).toEqual([255, 241, 214]);
    expect(colourFor({})(0.2)).toEqual([255, 241, 214]);
  });
});
