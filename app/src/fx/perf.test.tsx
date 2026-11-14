import { act, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DEFAULT_PREFS } from "../shell/prefs";
import { PrefsProvider } from "../shell/PrefsProvider";
import { MarkSwarm } from "./MarkSwarm";
import { MothSwarm } from "./MothSwarm";
import { TIER_BURST, perfTier } from "./perf";
import { SparkBurst } from "./SparkBurst";

type IOCb = (e: Array<{ isIntersecting: boolean }>) => void;
let io: Array<{ cb: IOCb }> = [];
const calls: Record<string, number> = {};
const countingCtx = new Proxy({}, {
  get: (_, k: string) => (k === "createRadialGradient" ? () => ({ addColorStop: () => undefined }) : () => void (calls[k] = (calls[k] ?? 0) + 1)),
  set: () => true,
});

const setTier = (t?: string) => (t ? (document.documentElement.dataset.perf = t) : delete document.documentElement.dataset.perf);

beforeEach(() => {
  io = [];
  for (const k of Object.keys(calls)) delete calls[k];
  vi.stubGlobal("matchMedia", (q: string) => ({ matches: false, media: q, addEventListener: () => undefined, removeEventListener: () => undefined }));
  vi.stubGlobal("IntersectionObserver", class { constructor(public cb: IOCb) { io.push(this); } observe() {} disconnect() {} });
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  vi.stubGlobal("Path2D", class {});
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(countingCtx as unknown as CanvasRenderingContext2D);
});

afterEach(() => {
  setTier();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  vi.useRealTimers();
});

describe("data-perf", () => {
  it("defaults to full and reads balanced and lite", () => {
    expect(perfTier()).toBe("full");
    setTier("balanced");
    expect(perfTier()).toBe("balanced");
    setTier("lite");
    expect(perfTier()).toBe("lite");
    setTier("nonsense");
    expect(perfTier()).toBe("full");
  });

  it("MarkSwarm is static in lite: no loop or observer", () => {
    setTier("lite");
    const raf = vi.spyOn(window, "requestAnimationFrame");
    render(<div><MarkSwarm /></div>);
    expect(io).toHaveLength(0);
    expect(raf).not.toHaveBeenCalled();
  });

  it("Auto never freezes the opening mark, even with an old slow verdict stored", () => {
    localStorage.setItem("moth.effects.auto", JSON.stringify({ tier: "lite", at: Date.now() }));
    render(<PrefsProvider initial={{ ...DEFAULT_PREFS, effects: "auto" }}><div><MarkSwarm /></div></PrefsProvider>);
    expect(perfTier()).not.toBe("lite");
    expect(io).toHaveLength(1);
    localStorage.clear();
  });

  it("MarkSwarm still animates in full", () => {
    render(<div><MarkSwarm /></div>);
    expect(io).toHaveLength(1);
  });

  it("MothSwarm draws one frame in lite and keeps going in full", () => {
    const run = () => {
      const raf = vi.spyOn(window, "requestAnimationFrame").mockImplementation((cb) => {
        if (raf.mock.calls.length < 5) cb(raf.mock.calls.length * 16);
        return 1;
      });
      const view = render(<div><MothSwarm n={3} /></div>);
      act(() => io[0]!.cb([{ isIntersecting: true }]));
      const n = raf.mock.calls.length;
      view.unmount();
      raf.mockRestore();
      io = [];
      return n;
    };
    expect(run()).toBe(5);
    setTier("lite");
    expect(run()).toBe(1);
  });

  it("scales the spark count by tier", () => {
    const sparks = (tier?: string) => {
      setTier(tier);
      vi.useFakeTimers();
      for (const k of Object.keys(calls)) delete calls[k];
      vi.spyOn(window, "requestAnimationFrame").mockImplementationOnce((cb) => {
        cb(1000);
        return 1;
      }).mockReturnValue(1);
      const { unmount } = render(<div><SparkBurst n={200} /></div>);
      act(() => vi.advanceTimersByTime(61));
      act(() => io[0]!.cb([{ isIntersecting: true }]));
      unmount();
      vi.useRealTimers();
      io = [];
      return (calls.drawImage ?? 0) + (calls.rotate ?? 0);
    };
    const full = sparks();
    const balanced = sparks("balanced");
    const lite = sparks("lite");
    expect(full).toBe(200);
    expect(balanced).toBe(Math.round(200 * TIER_BURST.balanced));
    expect(lite).toBe(Math.round(200 * TIER_BURST.lite));
  });
});

describe("year foil state", () => {
  it("is still under reduced motion, which stops its animation in CSS", async () => {
    const { YearCardFrame } = await import("./YearCardFrame");
    document.documentElement.dataset.motion = "reduce";
    const { container } = render(<YearCardFrame>x</YearCardFrame>);
    delete document.documentElement.dataset.motion;
    expect(container.querySelector(".fx-year")?.getAttribute("data-still")).toBe("true");
  });
});
