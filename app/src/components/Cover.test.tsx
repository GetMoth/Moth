import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import type { Glow } from "../bindings/Glow";
import { Cover } from "./Cover";
import { art } from "../brand/art";
import { coverFailed, coverImage, setCoverUrls } from "./coverImage";
import { glowStyle } from "./glowStyle";

describe("coverImage", () => {
  afterEach(() => setCoverUrls({}));

  it("gives the backend's cover url over an empty placeholder layer while it loads, so only the base colour shows", () => {
    setCoverUrls({ "1145360": "art://localhost/1145360_cover.jpg?v=1" });
    expect(coverImage("Hades", "1145360")).toMatch(/^url\("art:\/\/localhost\/1145360_cover\.jpg\?v=1"\), var\(--moth-cover-[0-9a-z]+, none\)$/);
  });

  it("uses only the placeholder for ids the backend gave no url, and for no id: gradients, never an image document", () => {
    setCoverUrls({ "1145360": "x" });
    for (const id of ["1145361", "gog:1", "epic:x", "local:y", undefined]) {
      const bg = coverImage("Hades", id);
      expect(bg).toBe(art("Hades"));
      expect(bg).not.toContain("url(");
      expect(bg).toContain("gradient(");
    }
  });

  it("draws the placeholder once the cover fails: in later answers, and through the custom property for backgrounds already drawn", async () => {
    setCoverUrls({ "20": "art://localhost/20_cover.jpg?v=1" });
    const loading = coverImage("Celeste", "20");
    const slot = /var\((--moth-cover-[0-9a-z]+), none\)/.exec(loading)![1]!;
    expect(document.documentElement.style.getPropertyValue(slot)).toBe("");
    coverFailed("art://localhost/20_cover.jpg?v=1");
    expect(coverImage("Celeste", "20")).toBe(art("Celeste"));
    await new Promise((r) => requestAnimationFrame(r));
    expect(document.documentElement.style.getPropertyValue(slot)).toBe(art("Celeste"));
    document.documentElement.style.removeProperty(slot);
  });

  it("knows a failure a cover <img> reported before any background asked for that address", () => {
    setCoverUrls({ "21": "art://localhost/21_cover.jpg?v=1" });
    const { container } = render(<Cover name="Celeste" appid="21" />);
    fireEvent.error(container.querySelector("img")!);
    expect(coverImage("Celeste", "21")).toBe(art("Celeste"));
  });
});

describe("glowStyle", () => {
  const g = (p: number, ring: Glow["ring"]): Glow => ({ brightness: 0.62 + 0.46 * p, saturate: 0.5 + 0.6 * p, ring, pool: p >= 0.35 ? p : 0, pull: p, moths: [] });

  it("follows the section 6.11 formulas", () => {
    expect(glowStyle(g(1, "strong"))).toEqual({
      filter: "brightness(1.08) saturate(1.10)",
      ring: "0 0 0 1px color-mix(in srgb,var(--cover-glow, var(--c-violet)) 80%,transparent),0 18px 50px -14px color-mix(in srgb,var(--cover-glow, var(--c-violet)) 95%,transparent)",
      pool: 1,
    });
    expect(glowStyle(g(0.4, "soft")).ring).toBe("0 0 0 1px color-mix(in srgb,var(--cover-glow, var(--c-violet)) 22%,transparent),0 12px 30px -18px color-mix(in srgb,var(--cover-glow, var(--c-violet)) 45%,transparent)");
    expect(glowStyle(g(0.1, "none")).ring).toBe("0 0 0 1px var(--color-neutral-900)");
  });
});

describe("Cover", () => {
  it("is labelled by the game name", () => {
    render(<Cover name="Hades" />);
    expect(screen.getByRole("img", { name: "Hades" })).toBeInTheDocument();
  });

  it("becomes a button when clickable", () => {
    render(<Cover name="Hades" onClick={() => undefined} />);
    expect(screen.getByRole("button", { name: "Hades" })).toBeInTheDocument();
  });
});

describe("CoverArt", () => {
  afterEach(() => setCoverUrls({}));
  const layer = (c: HTMLElement) => c.querySelector<HTMLElement>(".m-cover-art")!;

  it("loads a cached cover lazily and asynchronously over a flat base, with no placeholder drawn", () => {
    setCoverUrls({ "10": "art://localhost/10_library.jpg?v=1" });
    const { container } = render(<Cover name="Hades" appid="10" />);
    const img = container.querySelector("img")!;
    expect(img.getAttribute("src")).toBe("art://localhost/10_library.jpg?v=1");
    expect(img).toHaveAttribute("loading", "lazy");
    expect(img).toHaveAttribute("decoding", "async");
    expect(img).toHaveAttribute("data-loaded", "false");
    expect(layer(container).style.backgroundImage).toBe("");
    expect(layer(container)).toHaveAttribute("data-base", "flat");
  });

  it("fades the picture in when it has loaded", () => {
    setCoverUrls({ "10": "art://localhost/10_library.jpg?v=1" });
    const { container } = render(<Cover name="Hades" appid="10" />);
    const img = container.querySelector("img")!;
    fireEvent.load(img);
    expect(img).toHaveAttribute("data-loaded", "true");
  });

  it("draws the generated placeholder when the game has no cover, and again when the file fails to load", () => {
    const none = render(<Cover name="Hades" appid="99" />);
    expect(none.container.querySelector("img")).toBeNull();
    expect(layer(none.container)).not.toHaveAttribute("data-base");
    none.unmount();
    setCoverUrls({ "10": "art://localhost/10_library.jpg?v=1" });
    const failing = render(<Cover name="Hades" appid="10" />);
    fireEvent.error(failing.container.querySelector("img")!);
    expect(failing.container.querySelector("img")).toBeNull();
    expect(layer(failing.container)).not.toHaveAttribute("data-base");
  });

  it("draws the placeholder as gradients with the name as text, never an svg image", () => {
    const { container } = render(<Cover name="Hollow Knight" appid="98" />);
    expect(layer(container).style.backgroundImage).toContain("gradient(");
    expect(layer(container).style.backgroundImage).not.toContain("url(");
    expect([...container.querySelectorAll(".m-cover-ph-title > span")].map((s) => s.textContent)).toEqual(["Hollow", "Knight"]);
  });

  it("shows no lettering while a cover loads, or once it has", () => {
    setCoverUrls({ "11": "art://localhost/11_library.jpg?v=1" });
    const { container } = render(<Cover name="Hades" appid="11" />);
    expect(container.querySelector(".m-cover-ph")).toBeNull();
    fireEvent.load(container.querySelector("img")!);
    expect(container.querySelector(".m-cover-ph")).toBeNull();
  });
});
