import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { BrandLogo } from "./BrandLogo";
import { StoreBar } from "./StoreBar";

describe("BrandLogo", () => {
  it("draws a mask in the brand colour, on a tinted tile when asked", () => {
    const { container } = render(<BrandLogo id="gog" size={18} tile={30} />);
    const mark = container.querySelector<HTMLElement>(".m-brand-logo")!;
    expect(mark.style.getPropertyValue("--brand-c")).toBe("#b07ce0");
    expect(mark.style.getPropertyValue("--brand-url")).toMatch(/^url\("(data:image\/svg\+xml|\/)/);
    expect(mark.style.width).toBe("18px");
    expect(container.querySelector<HTMLElement>(".m-brand-tile")!.style.width).toBe("30px");
  });

  it("takes CSS lengths for the tile and the logo, so a TV can scale both with its unit", () => {
    const { container } = render(<BrandLogo id="gog" size="calc(22 * var(--tv-u))" tile="calc(36 * var(--tv-u))" />);
    const tile = container.querySelector<HTMLElement>(".m-brand-tile")!;
    expect(tile.style.width).toBe("calc(36 * var(--tv-u))");
    expect(tile.style.borderRadius).toContain("calc(36 * var(--tv-u))");
    expect(container.querySelector<HTMLElement>(".m-brand-logo")!.style.width).toBe("calc(22 * var(--tv-u))");
  });

  it("shows the initial for a store without a mark and the hatch for Before Moth", () => {
    const { container, rerender } = render(<BrandLogo id="HoYoverse" size={20} />);
    expect(container.querySelector(".m-brand-initial")).toHaveTextContent("H");
    rerender(<BrandLogo id="Before Moth" size={14} />);
    expect(container.querySelector<HTMLElement>(".m-brand-swatch")!.style.background).toContain("repeating-linear-gradient");
  });

  it("is hidden from assistive tech unless it is given a label", () => {
    const { container, rerender } = render(<BrandLogo id="steam" />);
    expect(container.firstElementChild).toHaveAttribute("aria-hidden", "true");
    rerender(<BrandLogo id="steam" label="Steam" />);
    expect(screen.getByRole("img", { name: "Steam" })).toBeInTheDocument();
  });
});

describe("StoreBar", () => {
  it("is one segment per store with the sentence as its name and tooltip", () => {
    const { container } = render(<StoreBar stores={["Steam", "GOG"]} />);
    const bar = screen.getByRole("img", { name: "On Steam · GOG" });
    expect(bar).toHaveAttribute("title", "On Steam · GOG");
    expect(Array.from(container.querySelectorAll<HTMLElement>("i")).map((i) => i.style.background)).toEqual(["rgb(102, 192, 244)", "rgb(176, 124, 224)"]);
  });

  it("draws nothing for a game on no store", () => {
    const { container } = render(<StoreBar stores={[]} />);
    expect(container).toBeEmptyDOMElement();
  });
});
