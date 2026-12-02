import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { SCROLL_HOLD_MS, createLoop } from "./loop";

type IOCb = (e: Array<{ isIntersecting: boolean }>) => void;
let io: Array<{ cb: IOCb; disconnect: ReturnType<typeof vi.fn> }> = [];
let queue: Array<(t: number) => void> = [];
const flush = (t = 16) => {
  const run = queue;
  queue = [];
  run.forEach((f) => f(t));
};

beforeEach(() => {
  io = [];
  queue = [];
  vi.stubGlobal("IntersectionObserver", class {
    disconnect = vi.fn();
    constructor(public cb: IOCb) { io.push(this); }
    observe() {}
  });
  vi.stubGlobal("requestAnimationFrame", (f: (t: number) => void) => queue.push(f));
  vi.stubGlobal("cancelAnimationFrame", () => undefined);
});

afterEach(() => vi.unstubAllGlobals());

describe("createLoop", () => {
  it("stops for good when the frame returns false, until restart", () => {
    const frame = vi.fn(() => false as const);
    const loop = createLoop(document.createElement("canvas"), frame);
    io[0]!.cb([{ isIntersecting: true }]);
    flush();
    expect(frame).toHaveBeenCalledTimes(1);
    expect(queue).toHaveLength(0);
    loop.sync();
    expect(queue).toHaveLength(0);
    loop.restart();
    flush();
    expect(frame).toHaveBeenCalledTimes(2);
  });

  it("a replacement loop on the same canvas runs once its observer reports it visible", () => {
    const cv = document.createElement("canvas");
    const first = createLoop(cv, () => false);
    io[0]!.cb([{ isIntersecting: true }]);
    flush();
    first.dispose();
    expect(io[0]!.disconnect).toHaveBeenCalled();
    const frame = vi.fn();
    createLoop(cv, frame);
    expect(queue).toHaveLength(0);
    io[1]!.cb([{ isIntersecting: true }]);
    flush();
    flush();
    expect(frame).toHaveBeenCalledTimes(2);
  });

  it("restart does nothing while the target is off screen", () => {
    const frame = vi.fn();
    const loop = createLoop(document.createElement("canvas"), frame);
    loop.restart();
    expect(queue).toHaveLength(0);
    io[0]!.cb([{ isIntersecting: true }]);
    flush();
    expect(frame).toHaveBeenCalledTimes(1);
  });
  it("pauses while the window is away unless whileAway is set", () => {
    document.documentElement.setAttribute("data-away", "");
    try {
      const plain = vi.fn();
      const intro = vi.fn();
      createLoop(document.createElement("canvas"), plain);
      createLoop(document.createElement("canvas"), intro, undefined, { whileAway: true });
      io.forEach((o) => o.cb([{ isIntersecting: true }]));
      flush();
      expect(plain).not.toHaveBeenCalled();
      expect(intro).toHaveBeenCalledTimes(1);
    } finally {
      document.documentElement.removeAttribute("data-away");
    }
  });

  it("holds its frame while the page scrolls and draws again once the wheel stops", () => {
    const now = vi.spyOn(performance, "now");
    now.mockReturnValue(10_000);
    const frame = vi.fn();
    createLoop(document.createElement("canvas"), frame);
    io[0]!.cb([{ isIntersecting: true }]);
    window.dispatchEvent(new Event("wheel"));
    flush(10_000);
    expect(frame).not.toHaveBeenCalled();
    now.mockReturnValue(10_000 + SCROLL_HOLD_MS + 1);
    flush(10_000 + SCROLL_HOLD_MS + 1);
    expect(frame).toHaveBeenCalledTimes(1);
    now.mockRestore();
  });
});
