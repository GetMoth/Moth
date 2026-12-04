import { render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { MarkProgress } from "./MarkProgress";

const calls: Record<string, number> = {};
const ctx = new Proxy(
  {},
  {
    get: (_, k: string) => {
      if (k === "createRadialGradient") return () => ({ addColorStop: () => undefined });
      if (k === "isPointInPath") return () => true;
      return () => void (calls[k] = (calls[k] ?? 0) + 1);
    },
    set: () => true,
  },
);
let raf: ReturnType<typeof vi.fn>;

beforeEach(() => {
  for (const k of Object.keys(calls)) delete calls[k];
  vi.stubGlobal("matchMedia", (q: string) => ({ matches: false, media: q, addEventListener: () => undefined, removeEventListener: () => undefined }));
  vi.stubGlobal("Path2D", class {});
  raf = vi.fn(() => 1);
  vi.stubGlobal("requestAnimationFrame", raf);
  vi.stubGlobal("cancelAnimationFrame", () => undefined);
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(ctx as unknown as CanvasRenderingContext2D);
});

afterEach(() => {
  delete document.documentElement.dataset.motion;
  delete document.documentElement.dataset.perf;
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("MarkProgress", () => {
  it("animates: it asks for frames and draws nothing before the first", () => {
    const { getByRole } = render(<MarkProgress size={46} label="Import progress" />);
    expect(getByRole("img", { name: "Import progress" })).not.toHaveAttribute("data-still");
    expect(raf).toHaveBeenCalledOnce();
    expect(calls.arc ?? 0).toBe(0);
  });

  it.each([
    ["data-motion reduce", () => (document.documentElement.dataset.motion = "reduce")],
    ["data-perf lite", () => (document.documentElement.dataset.perf = "lite")],
  ])("with %s it draws one still frame and asks for no more", (_, set) => {
    set();
    const { getByRole } = render(<MarkProgress size={46} value={0.5} label="Import progress" />);
    expect(getByRole("img")).toHaveAttribute("data-still", "true");
    expect(raf).not.toHaveBeenCalled();
    expect(calls.clearRect).toBe(1);
    expect(calls.arc).toBeGreaterThan(0);
  });

  it("a still mark draws again when the real share moves", () => {
    document.documentElement.dataset.motion = "reduce";
    const { rerender } = render(<MarkProgress size={46} value={0.2} label="Import progress" />);
    rerender(<MarkProgress size={46} value={0.6} label="Import progress" />);
    expect(calls.clearRect).toBe(2);
    expect(raf).not.toHaveBeenCalled();
  });
});
