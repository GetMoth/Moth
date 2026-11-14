import { describe, expect, it } from "vitest";
import { confirmIsEast, identify, padIds } from "./identify";

const XBOX = "Xbox 360 Controller (STANDARD GAMEPAD Vendor: 045e Product: 028e)";
const DUALSENSE = "Wireless Controller (Vendor: 054c Product: 09cc)";
const PRO = "Pro Controller (Vendor: 057e Product: 2009)";
const DECK = "Steam Deck (Vendor: 28de Product: 11ff)";

describe("identify", () => {
  it.each([
    [XBOX, "xbox"],
    [DUALSENSE, "playstation"],
    [PRO, "switch"],
    [DECK, "deck"],
    ["Mystery pad", "xbox"],
    ["", "xbox"],
  ])("%s is %s", (id, set) => {
    expect(identify(id)).toBe(set);
  });

  it("reads the Firefox id form", () => {
    expect(padIds("054c-09cc-Wireless Controller")).toEqual({ vendor: "054c", product: "09cc" });
    expect(identify("057e-2009-Pro Controller")).toBe("switch");
  });

  it("gives a Steam virtual pad (an Xbox 360 id) Deck glyphs on a Deck only", () => {
    expect(identify(XBOX, "auto", true)).toBe("deck");
    expect(identify(XBOX, "auto", false)).toBe("xbox");
    expect(identify(DUALSENSE, "auto", true)).toBe("playstation");
    expect(identify("Mystery pad", "auto", true)).toBe("deck");
  });

  it("lets the pref override the pad", () => {
    expect(identify(XBOX, "playstation")).toBe("playstation");
    expect(identify(PRO, "xbox")).toBe("xbox");
    expect(identify(XBOX, "nonsense")).toBe("xbox");
  });

  it("swaps confirm to the east button only for the Switch glyphs", () => {
    expect(confirmIsEast(identify(PRO))).toBe(true);
    expect(confirmIsEast(identify(PRO, "xbox"))).toBe(false);
    expect(confirmIsEast(identify(XBOX, "switch"))).toBe(true);
    expect(confirmIsEast(identify(DECK))).toBe(false);
  });
});
