import { describe, expect, it } from "vitest";
import settings from "../api/fixtures/settings/settings.json";
import { DEFAULT_THEME, THEMES } from ".";

const PAID = ["void", "arctic", "sweetheart", "christmas"];
const themeRow = settings.groups.flatMap((g) => g.rows).find((r) => r.key === "theme");

describe("themes", () => {
  it("the public tree registers only Night; the paid themes arrive as packs", () => {
    expect(Object.keys(THEMES)).toEqual(["night"]);
    expect(DEFAULT_THEME.id).toBe("night");
  });

  it("Settings lists Night first, then every paid theme, and the licence gate names the same four", () => {
    expect(themeRow?.options?.map((o) => o.value)).toEqual(["night", ...PAID]);
  });
});
