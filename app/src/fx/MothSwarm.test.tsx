import { act, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { MothSwarm } from "./MothSwarm";

type IO = { cb: (e: Array<{ isIntersecting: boolean }>) => void; disconnect: ReturnType<typeof vi.fn> };
type RO = { disconnect: ReturnType<typeof vi.fn> };

const fakeCtx = new Proxy({}, { get: (_, k) => (k === "createRadialGradient" ? () => ({ addColorStop: () => undefined }) : () => undefined) });
let io: IO[] = [];
let ro: RO[] = [];

function stubMotion(reduce: boolean) {
  vi.stubGlobal("matchMedia", (query: string) => ({ matches: query.includes("reduce") && reduce, media: query, addEventListener: () => undefined, removeEventListener: () => undefined }));
}

beforeEach(() => {
  io = [];
  ro = [];
  stubMotion(false);
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      disconnect = vi.fn();
      constructor(public cb: IO["cb"]) {
        io.push(this);
      }
      observe() {}
    },
  );
  vi.stubGlobal(
    "ResizeObserver",
    class {
      disconnect = vi.fn();
      constructor() {
        ro.push(this);
      }
      observe() {}
    },
  );
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("MothSwarm", () => {
  it("runs only while visible and cleans up on unmount", () => {
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(fakeCtx as unknown as CanvasRenderingContext2D);
    const raf = vi.spyOn(window, "requestAnimationFrame").mockReturnValue(7);
    const cancel = vi.spyOn(window, "cancelAnimationFrame").mockImplementation(() => undefined);
    const { unmount } = render(<div><MothSwarm n={3} /></div>);
    expect(raf).not.toHaveBeenCalled();
    act(() => io[0]!.cb([{ isIntersecting: true }]));
    expect(raf).toHaveBeenCalledTimes(1);
    act(() => io[0]!.cb([{ isIntersecting: false }]));
    expect(cancel).toHaveBeenCalledWith(7);
    act(() => io[0]!.cb([{ isIntersecting: true }]));
    cancel.mockClear();
    unmount();
    expect(cancel).toHaveBeenCalledWith(7);
    expect(io[0]!.disconnect).toHaveBeenCalled();
    expect(ro[0]!.disconnect).toHaveBeenCalled();
  });

  it("is not mounted under reduced motion", () => {
    stubMotion(true);
    const { container } = render(<div><MothSwarm /></div>);
    expect(container.querySelector("canvas")).toBeNull();
    expect(io).toHaveLength(0);
  });

  it("is not mounted when html says data-motion=reduce", () => {
    document.documentElement.setAttribute("data-motion", "reduce");
    const { container } = render(<div><MothSwarm /></div>);
    document.documentElement.removeAttribute("data-motion");
    expect(container.querySelector("canvas")).toBeNull();
  });

  it("draws a hidden, non-interactive canvas behind content when asked", () => {
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(fakeCtx as unknown as CanvasRenderingContext2D);
    const { container } = render(<div><MothSwarm behind pad={10} /></div>);
    const cv = container.querySelector("canvas")!;
    expect(cv.getAttribute("aria-hidden")).toBe("true");
    expect(cv.style.pointerEvents).toBe("none");
    expect(cv.style.zIndex).toBe("-1");
    expect(cv.style.left).toBe("-10px");
  });
});

describe("MothSwarm in lite", () => {
  it("keeps its loop going at 15 fps instead of standing still, and draws at the new size after a resize", () => {
    document.documentElement.dataset.perf = "lite";
    const cb: { ro?: () => void } = {};
    vi.stubGlobal("ResizeObserver", class { constructor(f: () => void) { cb.ro = f; } observe() {} disconnect() {} });
    const raf: Array<(t: number) => void> = [];
    vi.spyOn(window, "requestAnimationFrame").mockImplementation((f) => raf.push(f));
    const clears = vi.fn();
    const ctx = new Proxy({}, { get: (_, k) => (k === "createRadialGradient" ? () => ({ addColorStop: () => undefined }) : k === "setTransform" ? clears : () => undefined), set: () => true });
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(ctx as unknown as CanvasRenderingContext2D);
    let w = 100;
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(() => ({ width: w, height: 80 }) as DOMRect);
    render(<div><MothSwarm n={3} /></div>);
    act(() => io[0]!.cb([{ isIntersecting: true }]));
    const t0 = performance.now();
    raf.splice(0).forEach((f) => f(t0 + 100));
    expect(clears).toHaveBeenCalledTimes(1);
    raf.splice(0).forEach((f) => f(t0 + 116));
    expect(clears).toHaveBeenCalledTimes(1);
    expect(raf).toHaveLength(1);
    w = 140;
    act(() => cb.ro!());
    raf.splice(0).forEach((f) => f(t0 + 200));
    expect(clears).toHaveBeenCalledTimes(2);
    delete document.documentElement.dataset.perf;
  });
});
