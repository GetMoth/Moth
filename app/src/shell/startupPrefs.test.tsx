import { waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { renderApp } from "../testApp";
import { DEFAULT_PREFS } from "./prefs";

afterEach(() => {
  document.documentElement.removeAttribute("data-motion");
  document.documentElement.removeAttribute("data-a11y");
  document.documentElement.removeAttribute("data-lit");
  document.documentElement.style.removeProperty("--ui-zoom");
});

describe("display prefs at startup", () => {
  it("sets data-motion, data-a11y and the text scale before the first screen", async () => {
    renderApp("tonight", {}, { display: { ...DEFAULT_PREFS, reduce_motion: true, high_contrast: true, text_scale: 1.25, lit_by_play: false }, onboarding_done: true, first_run_due: false, language: "en", rtl: false });
    expect(document.documentElement.getAttribute("data-motion")).toBe("reduce");
    expect(document.documentElement.getAttribute("data-a11y")).toBe("hc");
    expect(document.documentElement.getAttribute("data-lit")).toBe("off");
    expect(document.documentElement.style.getPropertyValue("--ui-zoom")).toBe("1.25");
  });

  it("the Screen setting forces TV mode", async () => {
    renderApp("tonight", {}, { display: { ...DEFAULT_PREFS, screen: "tv" }, onboarding_done: true, first_run_due: false, language: "en", rtl: false });
    await waitFor(() => expect(document.documentElement.getAttribute("data-tv")).toBe("1"));
  });
});
