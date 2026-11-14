import { afterEach, describe, expect, it } from "vitest";
import { decide, judge, MEMORY_MS, MIN_FRAMES, p95, readStored, SLOW_P95_MS, SLOW_WINDOWS } from "./governor";

afterEach(() => localStorage.clear());

const frames = (ms: number, n = MIN_FRAMES) => Array.from({ length: n }, () => ms);

describe("effects governor", () => {
  it("steps down one tier only after several slow windows in a row, and never below balanced", () => {
    expect(decide("full", 0)).toBe("full");
    expect(decide("full", SLOW_WINDOWS - 1)).toBe("full");
    expect(decide("full", SLOW_WINDOWS)).toBe("balanced");
    expect(decide("balanced", 99)).toBe("balanced");
  });

  it("reads the p95 of a window", () => {
    expect(p95([16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 90])).toBe(90);
    expect(p95([])).toBe(0);
  });

  it("judges a window slow or fine, and ignores hidden or thin ones", () => {
    expect(judge(frames(SLOW_P95_MS + 10), false)).toBe(true);
    expect(judge(frames(16), false)).toBe(false);
    expect(judge(frames(100), true)).toBeNull();
    expect(judge(frames(100, MIN_FRAMES - 1), false)).toBeNull();
  });

  it("remembers a step down for at most an hour and never remembers lite", () => {
    expect(readStored()).toBe("full");
    const now = Date.now();
    localStorage.setItem("moth.effects.auto", JSON.stringify({ tier: "balanced", at: now }));
    expect(readStored(now + 1000)).toBe("balanced");
    expect(readStored(now + MEMORY_MS + 1)).toBe("full");
    localStorage.setItem("moth.effects.auto", JSON.stringify({ tier: "lite", at: now }));
    expect(readStored(now + 1000)).toBe("balanced");
    localStorage.setItem("moth.effects.auto", "not json");
    expect(readStored()).toBe("full");
  });
});
