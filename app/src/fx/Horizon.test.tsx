import { describe, expect, it } from "vitest";
import { edgeAt, heat, radiusPx } from "./horizonMath";

describe("horizon maths", () => {
  it("walks the rounded edge clockwise from the top-left, offset outward", () => {
    const top = edgeAt(0, 0, 200, 100, 10, 20);
    expect(top).toEqual({ x: 30, y: 20, nx: 0, ny: -1 });
    const out = edgeAt(0.1, 8, 200, 100, 10, 20);
    expect(out.y).toBeCloseTo(12);
    const right = edgeAt(0.4, 4, 200, 100, 0, 0);
    expect([right.x, right.y, right.nx]).toEqual([204, expect.closeTo(40), 1]);
  });

  it("draws round a child box at its own place inside the host, so the rim touches it", () => {
    expect(edgeAt(0, 0, 80, 80, 0, 20, 12, 12)).toEqual({ x: 32, y: 32, nx: 0, ny: -1 });
    const right = edgeAt(0.3, 0, 80, 80, 0, 20, 12, 12);
    expect([right.x, right.nx]).toEqual([112, 1]);
  });

  it("heats specks from silver to red to white-hot", () => {
    expect(heat(0)).toEqual([200, 200, 210]);
    expect(heat(0.85)).toEqual([214, 31, 58]);
    heat(1).forEach((c, i) => expect(c).toBeCloseTo([255, 240, 242][i]!));
  });

  it("reads percentage radii against the box, so circles stay circles", () => {
    expect(radiusPx("50%", 80, 80)).toBe(40);
    expect(radiusPx("12px", 80, 80)).toBe(12);
    expect(radiusPx("0px", 80, 80)).toBe(0);
  });
});
