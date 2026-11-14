import { describe, expect, it } from "vitest";
import { readTextScale } from "./useTextScale";

const probe = (height: number) => ({ getBoundingClientRect: () => ({ height }) });

describe("readTextScale", () => {
  it("is 1 at the default size", () => expect(readTextScale(probe(100))).toBe(1));
  it("follows the system text size", () => expect(readTextScale(probe(150))).toBe(1.5));
  it("stops at 200%", () => expect(readTextScale(probe(260))).toBe(2));
  it("never shrinks below 1", () => expect(readTextScale(probe(80))).toBe(1));
  it("is 1 when the probe has no size yet", () => expect(readTextScale(probe(0))).toBe(1));
});
