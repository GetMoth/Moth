import { describe, expect, it } from "vitest";
import { FIT_MIN, layoutHeight } from "./fit";

describe("TV fit", () => {
  it("leaves a chapter that fits alone", () => expect(layoutHeight(640, 500)).toBe(640));
  it("grows the layout box to what the content needs", () => expect(layoutHeight(640, 760)).toBe(760));
  it("never shrinks below the minimum scale", () => expect(layoutHeight(640, 2000)).toBeCloseTo(640 / FIT_MIN));
});
