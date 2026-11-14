import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { PadGlyph } from "./glyphs";
import type { GlyphSet } from "./identify";
import type { PromptButton } from "./prompts";

const text = (button: PromptButton, set: GlyphSet) => {
  const { container } = render(<PadGlyph button={button} set={set} />);
  return container.querySelector(".pad-glyph")!;
};

describe("PadGlyph", () => {
  it("draws Xbox letters and LB/RB, LT/RT", () => {
    expect(text("a", "xbox").textContent).toBe("A");
    expect(text("y", "xbox").textContent).toBe("Y");
    expect(text("lb", "xbox").textContent).toBe("LB");
    expect(text("rt", "xbox").textContent).toBe("RT");
    expect(text("rs", "xbox").textContent).toBe("RS");
  });

  it("draws the D-pad sides as arrows in every set", () => {
    for (const set of ["xbox", "playstation", "deck", "switch"] as const) {
      expect(text("left", set).querySelector("i")).toHaveClass("ph-arrow-left");
      expect(text("right", set).querySelector("i")).toHaveClass("ph-arrow-right");
    }
  });

  it("draws PlayStation face buttons as shapes, not letters or words", () => {
    for (const b of ["a", "b", "x", "y"] as const) {
      const el = text(b, "playstation");
      expect(el.querySelector("svg.pad-glyph-shape")).not.toBeNull();
      expect(el.textContent).toBe("");
    }
    expect(text("lb", "playstation").textContent).toBe("L1");
    expect(text("rt", "playstation").textContent).toBe("R2");
  });

  it("the Steam Deck uses Xbox letters with L1/R1/L2/R2", () => {
    expect(text("b", "deck").textContent).toBe("B");
    expect(text("lb", "deck").textContent).toBe("L1");
    expect(text("lt", "deck").textContent).toBe("L2");
    expect(text("rs", "deck").textContent).toBe("R");
  });

  it("Switch keeps its labels: X action shows as Y, ZL/ZR, plus and minus", () => {
    expect(text("a", "switch").textContent).toBe("A");
    expect(text("x", "switch").textContent).toBe("Y");
    expect(text("y", "switch").textContent).toBe("X");
    expect(text("lb", "switch").textContent).toBe("L");
    expect(text("lt", "switch").textContent).toBe("ZL");
    expect(text("menu", "switch").textContent).toBe("+");
    expect(text("view", "switch").textContent).toBe("−");
  });

  it("Menu, View and the D-pad are icons outside Switch", () => {
    expect(text("menu", "xbox").querySelector("i.ph-list")).not.toBeNull();
    expect(text("view", "playstation").querySelector("i.ph-copy")).not.toBeNull();
    expect(text("dpad", "deck").querySelector("i.ph-arrows-out-cardinal")).not.toBeNull();
  });

  it("is hidden from assistive tech (the label beside it says the action), carries its set, and sizes to 24 or 32", () => {
    const { container } = render(<PadGlyph button="a" set="switch" size={32} outline />);
    const el = container.querySelector(".pad-glyph")!;
    expect(el.getAttribute("aria-hidden")).toBe("true");
    expect(el.getAttribute("data-set")).toBe("switch");
    expect(el.getAttribute("data-size")).toBe("32");
    expect(el.getAttribute("data-outline")).toBe("true");
  });

  it("has no brand artwork: no images, no external urls", () => {
    for (const set of ["xbox", "playstation", "deck", "switch"] as const) {
      const { container } = render(<PadGlyph button="a" set={set} />);
      expect(container.querySelector("img, image, use")).toBeNull();
      expect(container.innerHTML).not.toMatch(/https?:/);
    }
  });
});
