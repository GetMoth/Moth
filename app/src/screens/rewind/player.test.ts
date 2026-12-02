import { describe, expect, it } from "vitest";
import { CHAPTER_MS, TICKS_PER_CHAPTER, TICK_MS, clampIndex, initialPlayer, isRightHalf, isRunning, progressLabel, reducePlayer, stopsAt } from "./player";

describe("player", () => {
  it("runs one chapter in 9 seconds", () => {
    expect(CHAPTER_MS).toBe(9000);
    expect(TICKS_PER_CHAPTER * TICK_MS).toBe(CHAPTER_MS);
  });

  it("moves, pauses, holds and restarts", () => {
    const moved = reducePlayer(initialPlayer, { type: "to", index: 3 });
    expect(moved).toMatchObject({ current: 3, epoch: 1 });
    expect(reducePlayer(moved, { type: "toggle" }).paused).toBe(true);
    expect(reducePlayer(moved, { type: "hold", on: true }).held).toBe(true);
    expect(reducePlayer({ ...moved, paused: true }, { type: "restart" })).toEqual({ current: 0, paused: false, held: false, epoch: 2 });
  });

  it("stops only on Share (16) and End (17)", () => {
    expect([1, 15, 16, 17].map(stopsAt)).toEqual([false, false, true, true]);
    expect(isRunning(initialPlayer, 15)).toBe(true);
    expect(isRunning(initialPlayer, 16)).toBe(false);
    expect(isRunning({ ...initialPlayer, held: true }, 2)).toBe(false);
    expect(isRunning({ ...initialPlayer, paused: true }, 2)).toBe(false);
  });

  it("labels, clamps and splits the screen", () => {
    expect(progressLabel("Top three", 3, 15)).toBe("Top three · 03 / 15");
    expect([-1, 4, 99].map((i) => clampIndex(i, 5))).toEqual([0, 4, 4]);
    expect([isRightHalf(499, 0, 1000), isRightHalf(500, 0, 1000)]).toEqual([false, true]);
  });
});
