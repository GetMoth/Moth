import { describe, expect, it } from "vitest";
import { hoursText, pieSlices } from "./pie";

describe("pie", () => {
  it("slices share the circle, skip empties and keep their index", () => {
    const s = pieSlices([3, 0, 1]);
    expect(s.map((x) => x.index)).toEqual([0, 2]);
    expect(s[0]!.share).toBeCloseTo(0.75);
    expect(s[1]!.end).toBeCloseTo(Math.PI * 2);
  });

  it("a single value is a full circle", () => {
    const [s] = pieSlices([5]);
    expect(s!.full).toBe(true);
  });

  it("nothing to show gives no slices", () => {
    expect(pieSlices([0, 0])).toEqual([]);
  });

  it("formats hours without a trailing .0", () => {
    expect(hoursText(552.016)).toBe("552h");
    expect(hoursText(17.46)).toBe("17.5h");
    expect(hoursText(1204.5)).toBe("1,204.5h");
  });
});
