import { afterEach, describe, expect, it, vi } from "vitest";
import { forgetScroll, rememberScroll, savedScroll, scrollWhenReachable } from "./scrollMemory";

afterEach(() => forgetScroll());

function fakeWindow(heights: number[]) {
  const frames: Array<() => void> = [];
  let tall = 0;
  const win = {
    innerHeight: 800,
    scrollTo: vi.fn(),
    requestAnimationFrame: (f: FrameRequestCallback) => frames.push(() => f(0)),
    cancelAnimationFrame: () => frames.splice(0),
  };
  const style = { overflowAnchor: "" };
  const doc = { documentElement: { style, get scrollHeight() { return heights[Math.min(tall, heights.length - 1)] ?? 0; } } };
  const tick = () => {
    frames.shift()?.();
    tall++;
  };
  return { win, doc, style, tick, frames };
}

describe("scroll memory", () => {
  it("remembers where a screen was left and forgets a top position", () => {
    rememberScroll("library", 640.4);
    expect(savedScroll("library")).toBe(640);
    rememberScroll("library", 0);
    expect(savedScroll("library")).toBe(0);
    expect(savedScroll("year")).toBe(0);
  });

  it("waits until the page is tall enough, then scrolls once", () => {
    const f = fakeWindow([500, 900, 1600]);
    scrollWhenReachable(700, f.win, f.doc);
    f.tick();
    expect(f.win.scrollTo).not.toHaveBeenCalled();
    f.tick();
    f.tick();
    expect(f.win.scrollTo).toHaveBeenCalledTimes(1);
    expect(f.win.scrollTo).toHaveBeenCalledWith({ top: 700 });
  });

  it("gives up on a page that never grows and settles at its bottom", () => {
    const f = fakeWindow([1000]);
    scrollWhenReachable(5000, f.win, f.doc);
    for (let i = 0; i < 40; i++) f.tick();
    expect(f.win.scrollTo).toHaveBeenCalledTimes(1);
    expect(f.win.scrollTo).toHaveBeenCalledWith({ top: 200 });
  });

  it("does nothing for the top, and can be cancelled", () => {
    const f = fakeWindow([2000]);
    scrollWhenReachable(0, f.win, f.doc);
    expect(f.frames).toHaveLength(0);
    const stop = scrollWhenReachable(900, f.win, f.doc);
    stop();
    f.tick();
    expect(f.win.scrollTo).not.toHaveBeenCalled();
  });

  // The Library came back 50 px off (docs/PERFORMANCE.md, pass seven): the windowed grid made the page tall enough
  // before the saved views row above it arrived, and scroll anchoring then moved the page down by that row.
  it("keeps scroll anchoring off until the page has settled after the restore, then puts it back", () => {
    const f = fakeWindow([500, 12000]);
    f.style.overflowAnchor = "auto";
    scrollWhenReachable(10000, f.win, f.doc);
    expect(f.style.overflowAnchor).toBe("none");
    f.tick();
    f.tick();
    expect(f.win.scrollTo).toHaveBeenCalledWith({ top: 10000 });
    for (let i = 0; i < 59; i++) f.tick();
    expect(f.style.overflowAnchor).toBe("none");
    for (let i = 0; i < 5; i++) f.tick();
    expect(f.style.overflowAnchor).toBe("auto");
    expect(f.frames).toHaveLength(0);
    expect(f.win.scrollTo).toHaveBeenCalledTimes(1);
  });

  it("puts scroll anchoring back when the restore is cancelled, and leaves it alone for the top", () => {
    const f = fakeWindow([500]);
    const stop = scrollWhenReachable(10000, f.win, f.doc);
    expect(f.style.overflowAnchor).toBe("none");
    stop();
    expect(f.style.overflowAnchor).toBe("");
    scrollWhenReachable(0, f.win, f.doc);
    expect(f.style.overflowAnchor).toBe("");
  });
});
