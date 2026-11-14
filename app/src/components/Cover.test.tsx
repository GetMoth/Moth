import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import type { Glow } from "../bindings/Glow";
import { Cover } from "./Cover";
import { coverImage, setCoverUrls } from "./coverImage";
import { glowStyle } from "./glowStyle";

describe("coverImage", () => {
  afterEach(() => setCoverUrls({}));

  it("layers the backend's cover url over the placeholder", () => {
    setCoverUrls({ "1145360": "art://localhost/1145360_cover.jpg?v=1" });
    expect(coverImage("Hades", "1145360").startsWith('url("art://localhost/1145360_cover.jpg?v=1"), url("data:image/svg+xml,')).toBe(true);
  });

  it("uses only the placeholder for ids the backend gave no url, and for no id", () => {
    setCoverUrls({ "1145360": "x" });
    for (const id of ["1145361", "gog:1", "epic:x", "local:y", undefined]) {
      expect(coverImage("Hades", id).startsWith('url("data:image/svg+xml,')).toBe(true);
    }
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
});
