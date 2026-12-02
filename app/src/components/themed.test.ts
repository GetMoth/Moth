import { describe, expect, it } from "vitest";
import { themed } from "./themed";

describe("themed", () => {
  it("turns a hex colour into a theme variable with the colour as fallback", () => {
    expect(themed("#C3AEFF")).toBe("var(--k-c3aeff, #C3AEFF)");
  });

  it("passes anything else through", () => {
    expect(themed("var(--c-violet)")).toBe("var(--c-violet)");
    expect(themed("#fff")).toBe("#fff");
  });
});
