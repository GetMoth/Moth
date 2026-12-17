// @vitest-environment jsdom
import { act, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { THEMES, themeSpec, useThemeSpec } from ".";
import { DEFAULT_PREFS, PrefsContext } from "../shell/prefs";
import { registerPack, specFromPack, unregisterPack } from "./packs";
import { CARD_STYLES, cardStyle } from "../screens/rewind/share/theme";

const spec = (over: Record<string, unknown> = {}) =>
  JSON.stringify({
    id: "testpack",
    effect: "moths",
    dust: "drift",
    glow: "1,2,3",
    speck: "#aabbcc",
    mark: { ramp: [[0, [255, 255, 255]], [1, [0, 0, 0]]], btn: [10, 10, 10] },
    sparks: ["1,2,3"],
    bokeh: ["1,2,3"],
    art: { pairs: [["#111111", "#222222"]], ground: "#000000", faint: "#000000", light: "#ffffff", wing: ["#ffffff", "#eeeeee", "#dddddd"], ink: "#ffffff", flat: "#000000", flatInk: "#ffffff" },
    backdrop: { kind: "aurora" },
    ...over,
  });

afterEach(() => unregisterPack("testpack"));

describe("theme packs", () => {
  it("turns the plain-data spec into a ThemeSpec whose mark ramp runs from head to base", () => {
    const s = specFromPack(spec(), "testpack");
    expect(s?.mark.colour(0)).toEqual([255, 255, 255]);
    expect(s?.mark.colour(1)).toEqual([0, 0, 0]);
  });

  it("takes a pack whose moving effect this build does not carry", () => {
    expect(specFromPack(spec({ effect: "horizon" }), "testpack")?.effect).toBe("horizon");
  });

  it("refuses a spec for another theme, a bad effect or text that is not JSON", () => {
    expect(specFromPack(spec(), "other")).toBeNull();
    expect(specFromPack(spec({ effect: "Not a name!" }), "testpack")).toBeNull();
    expect(specFromPack(spec({ mark: { ramp: [[0, [1, 2, 3]]], btn: [1, 2, 3] } }), "testpack")).toBeNull();
    expect(specFromPack("{", "testpack")).toBeNull();
  });

  it("registers the pack's CSS and spec, then removes both and falls back to Night", () => {
    expect(registerPack("testpack", { css: ".x{color:red}", spec: spec(), effect: null })).toBe(true);
    expect(document.querySelector('style[data-theme-pack="testpack"]')?.textContent).toBe(".x{color:red}");
    expect(themeSpec("testpack").id).toBe("testpack");
    unregisterPack("testpack");
    expect(document.querySelector('style[data-theme-pack="testpack"]')).toBeNull();
    expect(THEMES.testpack).toBeUndefined();
    expect(themeSpec("testpack").id).toBe("night");
  });

  it("gives the share card the pack's colours while it is unlocked, and refuses a malformed card", () => {
    const look = { base: "#000000", border: [["#111111", 0], ["#222222", 1]], glowA: "rgba(0,0,0,0)", glowB: "rgba(0,0,0,0)", text: [["#ffffff", 0], ["#eeeeee", 1]], shadow: "none", swatch: "#333333" };
    const card = { looks: { dusk: look, ember: look, aurora: look }, ink: { text: "#fff", dim: "#ccc", faint: "#999", line: "#444", accent: "#f00" }, radius: 4, mark: [["#ffffff", 0], ["#000000", 1]] };
    expect(registerPack("testpack", { css: "", spec: spec({ card }), effect: null })).toBe(true);
    expect(cardStyle("testpack")).toMatchObject({ radius: 4, deco: "none", ink: { accent: "#f00" } });
    unregisterPack("testpack");
    expect(cardStyle("testpack")).toBe(CARD_STYLES.night);
    expect(specFromPack(spec({ card: { ...card, radius: "4" } }), "testpack")).toBeNull();
  });

  it("registers nothing when the spec is bad", () => {
    expect(registerPack("testpack", { css: ".x{}", spec: "{}", effect: null })).toBe(false);
    expect(document.querySelector('style[data-theme-pack="testpack"]')).toBeNull();
  });

  it("redraws a component on the chosen theme once its pack arrives, not on the next unrelated render", () => {
    const Name = () => <span>{useThemeSpec().id}</span>;
    render(
      <PrefsContext.Provider value={{ prefs: { ...DEFAULT_PREFS, theme: "testpack" }, setPrefs: () => {} }}>
        <Name />
      </PrefsContext.Provider>,
    );
    expect(screen.getByText("night")).toBeInTheDocument();
    act(() => void registerPack("testpack", { css: "", spec: spec(), effect: null }));
    expect(screen.getByText("testpack")).toBeInTheDocument();
  });
});
