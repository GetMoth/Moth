import { act, render, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { CountUp } from "./CountUp";
import { MarkSwarm } from "./MarkSwarm";
import { MothSwarm } from "./MothSwarm";
import { SparkBurst } from "./SparkBurst";
import { useReducedMotion } from "./useReducedMotion";

type Listener = () => void;
let osReduce = false;
let mqListeners: Listener[] = [];

function stubMatchMedia() {
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: query.includes("reduce") && osReduce,
    media: query,
    addEventListener: (_: string, l: Listener) => mqListeners.push(l),
    removeEventListener: (_: string, l: Listener) => {
      mqListeners = mqListeners.filter((x) => x !== l);
    },
  }));
}

beforeEach(() => {
  osReduce = false;
  mqListeners = [];
  stubMatchMedia();
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  vi.useRealTimers();
  document.documentElement.removeAttribute("data-motion");
});

describe("useReducedMotion", () => {
  it("follows the OS setting live", () => {
    const { result } = renderHook(() => useReducedMotion());
    expect(result.current).toBe(false);
    osReduce = true;
    act(() => mqListeners.forEach((l) => l()));
    expect(result.current).toBe(true);
  });

  it("can be forced with data-motion=reduce on html, and released again", async () => {
    const { result } = renderHook(() => useReducedMotion());
    expect(result.current).toBe(false);
    await act(async () => {
      document.documentElement.setAttribute("data-motion", "reduce");
      await Promise.resolve();
    });
    expect(result.current).toBe(true);
    await act(async () => {
      document.documentElement.removeAttribute("data-motion");
      await Promise.resolve();
    });
    expect(result.current).toBe(false);
  });
});

describe("CountUp", () => {
  it("shows the final value at once under reduced motion", () => {
    osReduce = true;
    const { container } = render(<CountUp to={812} />);
    expect(container.textContent).toBe("812");
  });

  it("counts from zero and snaps to the final value", () => {
    vi.useFakeTimers();
    const raf = vi.spyOn(window, "requestAnimationFrame").mockImplementation(() => 1);
    const { container } = render(<CountUp to={812} dur={2200} />);
    expect(container.textContent).toBe("0");
    expect(raf).toHaveBeenCalled();
    act(() => vi.advanceTimersByTime(2350));
    expect(container.textContent).toBe("812");
  });
});

describe("CountUp live", () => {
  it("carries on from the number shown when the target moves", () => {
    vi.useFakeTimers();
    vi.spyOn(window, "requestAnimationFrame").mockImplementation(() => 1);
    const { container, rerender } = render(<CountUp to={100} live dur={1000} />);
    act(() => vi.advanceTimersByTime(1200));
    expect(container.textContent).toBe("100");
    rerender(<CountUp to={200} live dur={1000} />);
    expect(container.textContent).toBe("100");
    act(() => vi.advanceTimersByTime(1200));
    expect(container.textContent).toBe("200");
    vi.useRealTimers();
  });
});

describe("canvas effects", () => {
  const observers = { io: [] as Array<{ cb: (e: Array<{ isIntersecting: boolean }>) => void; disconnect: ReturnType<typeof vi.fn> }>, ro: [] as Array<{ disconnect: ReturnType<typeof vi.fn> }> };
  const fakeCtx = new Proxy({}, { get: (_, k) => (k === "createRadialGradient" ? () => ({ addColorStop: () => undefined }) : () => undefined) });

  beforeEach(() => {
    observers.io = [];
    observers.ro = [];
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        disconnect = vi.fn();
        constructor(public cb: (e: Array<{ isIntersecting: boolean }>) => void) {
          observers.io.push(this);
        }
        observe() {}
      },
    );
    vi.stubGlobal(
      "ResizeObserver",
      class {
        disconnect = vi.fn();
        constructor() {
          observers.ro.push(this);
        }
        observe() {}
      },
    );
  });

  it("effects tolerate a missing 2d context", () => {
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
    expect(() => {
      const a = render(<div><MothSwarm /></div>);
      const b = render(<div><MarkSwarm /></div>);
      const c = render(<div><SparkBurst /></div>);
      a.unmount();
      b.unmount();
      c.unmount();
    }).not.toThrow();
  });

  it("SparkBurst starts after 60ms, stops when hidden and cancels on unmount", () => {
    vi.useFakeTimers();
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(fakeCtx as unknown as CanvasRenderingContext2D);
    const raf = vi.spyOn(window, "requestAnimationFrame").mockReturnValue(9);
    const cancel = vi.spyOn(window, "cancelAnimationFrame").mockImplementation(() => undefined);
    const { unmount } = render(<div><SparkBurst /></div>);
    act(() => vi.advanceTimersByTime(59));
    expect(observers.io).toHaveLength(0);
    act(() => vi.advanceTimersByTime(2));
    act(() => observers.io[0]!.cb([{ isIntersecting: true }]));
    expect(raf).toHaveBeenCalled();
    unmount();
    expect(cancel).toHaveBeenCalledWith(9);
    expect(observers.io[0]!.disconnect).toHaveBeenCalled();
  });

  it("SparkBurst mounts nothing under reduced motion", () => {
    osReduce = true;
    const { container } = render(<div><SparkBurst /></div>);
    expect(container.querySelector("canvas")).toBeNull();
  });
});

describe("Dust", () => {
  it("draws one still frame under reduced motion and starts no loop", async () => {
    const { Dust } = await import("./Dust");
    osReduce = true;
    const raf = vi.spyOn(window, "requestAnimationFrame").mockReturnValue(1);
    const { container } = render(<Dust n={10} />);
    expect(container.querySelector("canvas[data-fx='dust']")).not.toBeNull();
    expect(raf).not.toHaveBeenCalled();
  });
});
