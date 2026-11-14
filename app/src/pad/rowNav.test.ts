import { describe, expect, it } from "vitest";
import { nearestX, nextStage, stepInRow, type Stage } from "./rowNav";

describe("nearestX", () => {
  it("picks the closest centre and the first of equals", () => {
    expect(nearestX([100, 400, 700], 380)).toBe(1);
    expect(nearestX([100, 300], 200)).toBe(0);
    expect(nearestX([], 5)).toBe(-1);
  });
});

describe("stepInRow", () => {
  it("steps and stops at the ends", () => {
    expect(stepInRow(3, 0, 1)).toBe(1);
    expect(stepInRow(3, 2, 1)).toBeNull();
    expect(stepInRow(3, 0, -1)).toBeNull();
    expect(stepInRow(3, 2, -1)).toBe(1);
  });
});

describe("nextStage", () => {
  const all = () => true;
  const without = (...gone: Stage[]) => (s: Stage) => !gone.includes(s);

  it("goes hero, picks, covers down and covers, header, picks, hero up", () => {
    expect(nextStage("hero", 1, all)).toBe("pick");
    expect(nextStage("pick", 1, all)).toBe("up");
    expect(nextStage("up", -1, all)).toBe("head");
    expect(nextStage("head", -1, all)).toBe("pick");
    expect(nextStage("pick", -1, all)).toBe("hero");
    expect(nextStage("head", 1, all)).toBe("up");
  });

  it("ends at the chips going up and the covers going down", () => {
    expect(nextStage("chips", -1, all)).toBeNull();
    expect(nextStage("up", 1, all)).toBeNull();
  });

  it("passes over empty stages", () => {
    expect(nextStage("hero", 1, without("pick"))).toBe("up");
    expect(nextStage("up", -1, without("head", "pick"))).toBe("hero");
    expect(nextStage("up", -1, without("head"))).toBe("pick");
  });
});
