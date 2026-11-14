import { fireEvent, render } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { DisplayProvider } from "../shell/DisplayProvider";
import { CoverArt } from "./CoverArt";
import { coverImage, onCoverFlagsChanged, setCoverUrls, setFlatCovers } from "./coverImage";

const tv = (ui: React.ReactNode) => render(<DisplayProvider search="?tv=1" ua="x" deck={false} applyToDocument={false}>{ui}</DisplayProvider>);

afterEach(() => {
  setCoverUrls({});
  setFlatCovers(false);
});

describe("missing covers in TV mode (frame 1v)", () => {
  it("a game without a cover is a flat tile with its name, not the generated art", () => {
    const { container } = tv(<CoverArt name="Pentiment" appid="1" />);
    const art = container.querySelector<HTMLElement>(".m-cover-art")!;
    expect(art).toHaveAttribute("data-base", "tile");
    expect(art.style.backgroundImage).toBe("");
    expect(art.querySelector(".m-cover-name")).toHaveTextContent("Pentiment");
  });

  it("the name shows at once while the picture loads, then the picture takes over (opacity only)", () => {
    setCoverUrls({ "1": "art://localhost/1_cover.jpg" });
    const { container } = tv(<CoverArt name="Pentiment" appid="1" />);
    expect(container.querySelector(".m-cover-name")).toHaveTextContent("Pentiment");
    const img = container.querySelector<HTMLImageElement>("img.m-cover-img")!;
    expect(img).toHaveAttribute("data-loaded", "false");
    fireEvent.load(img);
    expect(img).toHaveAttribute("data-loaded", "true");
    expect(container.querySelector(".m-cover-name")).toBeNull();
  });

  it("a cover that cannot be loaded (offline) becomes the named tile", () => {
    setCoverUrls({ "1": "art://localhost/1_cover.jpg" });
    const { container } = tv(<CoverArt name="Pentiment" appid="1" />);
    fireEvent.error(container.querySelector("img.m-cover-img")!);
    expect(container.querySelector(".m-cover-art")).toHaveAttribute("data-base", "tile");
    expect(container.querySelector(".m-cover-name")).toHaveTextContent("Pentiment");
    expect(container.querySelector("img")).toBeNull();
  });

  it("the picture sits in a box the page already sized: the art layer is absolute, so nothing moves when it arrives", () => {
    const { container } = tv(<CoverArt name="Pentiment" appid="1" />);
    expect(container.querySelectorAll(".m-cover-art > :not(.m-cover-name):not(img)").length).toBe(0);
  });

  it("the desktop keeps the generated art and shows no name layer", () => {
    const { container } = render(<DisplayProvider search="" ua="x" deck={false} applyToDocument={false}><CoverArt name="Pentiment" appid="1" /></DisplayProvider>);
    expect(container.querySelector(".m-cover-name")).toBeNull();
    expect(container.querySelector(".m-cover-art")).not.toHaveAttribute("data-base");
  });
});

describe("coverImage in TV mode", () => {
  it("falls back to a flat tile with only the name", () => {
    const art = coverImage("Pentiment", "1");
    setFlatCovers(true);
    const flat = coverImage("Pentiment", "1");
    expect(flat).not.toBe(art);
    const svg = decodeURIComponent(flat);
    expect(svg).toContain("#15131f");
    expect(svg).toContain("PENTIMENT");
    expect(svg).not.toContain("NO COVER YET");
  });
});

describe("cover flag changes", () => {
  it("tell subscribers once per change, not on a repeat", () => {
    let calls = 0;
    const off = onCoverFlagsChanged(() => calls++);
    setFlatCovers(true);
    setFlatCovers(true);
    setFlatCovers(false);
    off();
    expect(calls).toBe(2);
  });
});
