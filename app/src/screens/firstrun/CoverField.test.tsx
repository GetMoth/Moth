import { fireEvent, render } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { FirstRunCoverLight } from "../../bindings/FirstRunCoverLight";
import { setCoverUrls } from "../../components/coverImage";
import { CoverWall } from "./CoverField";
import { wallLayout } from "./fieldLayout";

const cover: FirstRunCoverLight = { appid: "620", name: "Portal 2", hours: 12, lit: true, brightness: 1, hours_label: "12h" };

describe("CoverWall", () => {
  it("a cover that has developed stays in when its Steam address turns into the stored file, and only the picture swaps", () => {
    setCoverUrls({ "620": "https://cdn.cloudflare.steamstatic.com/steam/apps/620/library_600x900.jpg" });
    const { container, rerender } = render(<CoverWall covers={[cover]} hero={null} />);
    const real = () => container.querySelector(".fr-cv-real")!;
    const img = () => container.querySelector<HTMLImageElement>(".fr-cv-real img")!;
    expect(real()).not.toHaveAttribute("data-in");
    fireEvent.load(img());
    expect(real()).toHaveAttribute("data-in");
    setCoverUrls({ "620": "art://localhost/620.jpg?v=1" });
    rerender(<CoverWall covers={[{ ...cover }]} hero={null} />);
    expect(img().getAttribute("src")).toContain("art://localhost/620.jpg");
    expect(real()).toHaveAttribute("data-in");
    expect(img()).toHaveAttribute("data-loaded", "true");
  });

  it("lays the wall out in the page's own pixels when the shell zooms the page", () => {
    document.documentElement.style.setProperty("--ui-zoom", "2");
    try {
      const covers = Array.from({ length: 40 }, (_, i) => ({ ...cover, appid: `g${i}` }));
      const { container } = render(<CoverWall covers={covers} hero={null} />);
      const at = wallLayout(40, window.innerWidth / 2, window.innerHeight / 2);
      expect(container.querySelector<HTMLElement>(".fr-lgrid")!.style.getPropertyValue("--cv-w")).toBe(`${at.width}px`);
      expect(at.width).not.toBe(wallLayout(40, window.innerWidth, window.innerHeight).width);
    } finally {
      document.documentElement.style.removeProperty("--ui-zoom");
    }
  });
});
