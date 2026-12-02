import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { PerfTier } from "./perf";
import { advance, decide, judge, median, MEMORY_MS, MIN_FRAMES, readStored, SAMPLE_MS, SLOW_FRAME_MS, SLOW_WINDOWS, startGovernor, WARMUP_MS, type GovernorState } from "./governor";

afterEach(() => localStorage.clear());

const frames = (ms: number, n = Math.max(MIN_FRAMES, Math.floor(SAMPLE_MS / ms))) => Array.from({ length: n }, () => ms);
const smooth = frames(16.7);
const slow = frames(60);
/** 2 fps, the Rewind on a WebKitGTK machine without GL: six frames in a 3 s window. */
const crawl = frames(500);
/** Smooth with a few long frames (a chunk loading): one hitch is not "slow". */
const hitchy = [...frames(16.7, 170), ...frames(200, 10)];

const run = (windows: number[][], from: PerfTier = "full") => windows.reduce<GovernorState>((s, w) => advance(s, w, false), { tier: from, streak: 0 });

describe("effects governor", () => {
  it("steps down one tier only after several slow windows in a row, down to lite", () => {
    expect(decide("full", 0)).toBe("full");
    expect(decide("full", SLOW_WINDOWS - 1)).toBe("full");
    expect(decide("full", SLOW_WINDOWS)).toBe("balanced");
    expect(decide("balanced", SLOW_WINDOWS)).toBe("lite");
    expect(decide("lite", 99)).toBe("lite");
  });

  it("reads the median of a window", () => {
    expect(median([16, 16, 16, 90, 90])).toBe(16);
    expect(median([])).toBe(0);
  });

  it("judges a window by most of its frames, and ignores hidden or thin ones", () => {
    expect(judge(frames(SLOW_FRAME_MS + 10), false)).toBe(true);
    expect(judge(smooth, false)).toBe(false);
    expect(judge(hitchy, false)).toBe(false);
    expect(judge(crawl, false)).toBe(true);
    expect(judge(slow, true)).toBeNull();
    expect(judge(frames(100, MIN_FRAMES - 1), false)).toBeNull();
  });

  it("walks fake frame timings: smooth stays, consistently slow steps down one tier at a time, never up", () => {
    expect(run([smooth, smooth, hitchy, smooth])).toEqual({ tier: "full", streak: 0 });
    expect(run([slow, slow, smooth, slow, slow])).toEqual({ tier: "full", streak: 2 });
    expect(run([crawl, crawl, crawl])).toEqual({ tier: "balanced", streak: 0 });
    expect(run([slow, slow, slow, slow, slow, slow])).toEqual({ tier: "lite", streak: 0 });
    expect(run([slow, slow, slow, smooth, smooth, smooth])).toEqual({ tier: "balanced", streak: 0 });
    expect(run([smooth, smooth, smooth], "lite").tier).toBe("lite");
  });

  it("an ignored window (hidden) neither counts nor breaks a slow streak", () => {
    const s = advance(run([slow, slow]), slow, true);
    expect(s).toEqual({ tier: "full", streak: 2 });
    expect(advance(s, slow, false).tier).toBe("balanced");
  });

  it("remembers the tier on this device for a month, lite included", () => {
    expect(readStored()).toBe("full");
    const now = Date.now();
    localStorage.setItem("moth.effects.auto", JSON.stringify({ tier: "balanced", at: now }));
    expect(readStored(now + 3600 * 1000)).toBe("balanced");
    expect(readStored(now + MEMORY_MS + 1)).toBe("full");
    localStorage.setItem("moth.effects.auto", JSON.stringify({ tier: "lite", at: now }));
    expect(readStored(now + 1000)).toBe("lite");
    localStorage.setItem("moth.effects.auto", JSON.stringify({ tier: "nonsense", at: now }));
    expect(readStored(now + 1000)).toBe("full");
    localStorage.setItem("moth.effects.auto", "not json");
    expect(readStored()).toBe("full");
  });
});

describe("startGovernor", () => {
  let frameMs = 16;
  let rafs = 0;
  beforeEach(() => {
    vi.useFakeTimers();
    rafs = 0;
    vi.stubGlobal("requestAnimationFrame", (f: (t: number) => void) => {
      rafs++;
      return setTimeout(() => f(performance.now()), frameMs) as unknown as number;
    });
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  const go = async (ms: number, animating = () => true) => {
    const tiers: PerfTier[] = [];
    const stop = startGovernor((t) => tiers.push(t), { animating });
    await vi.advanceTimersByTimeAsync(ms);
    stop();
    return tiers;
  };

  it("on a machine drawing 10 fps steps to balanced within about 15 s, then to lite, and remembers it", async () => {
    frameMs = 100;
    const tiers = await go(WARMUP_MS + SLOW_WINDOWS * (SAMPLE_MS + 200) + 500);
    expect(tiers).toEqual(["full", "balanced"]);
    expect(readStored()).toBe("balanced");
    const more = await go(60_000);
    expect(more).toEqual(["balanced", "lite"]);
    expect(readStored()).toBe("lite");
  });

  it("leaves a smooth machine on full", async () => {
    frameMs = 16;
    expect(await go(120_000)).toEqual(["full"]);
    expect(localStorage.getItem("moth.effects.auto")).toBeNull();
  });

  it("does not measure while nothing animates", async () => {
    frameMs = 100;
    expect(await go(60_000, () => false)).toEqual(["full"]);
    expect(rafs).toBe(0);
  });

  it("stops measuring once at lite", async () => {
    localStorage.setItem("moth.effects.auto", JSON.stringify({ tier: "lite", at: Date.now() }));
    frameMs = 100;
    expect(await go(60_000)).toEqual(["lite"]);
    expect(rafs).toBe(0);
  });
});
