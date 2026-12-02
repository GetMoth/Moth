import { fireEvent, render } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { DisplayProvider } from "../shell/DisplayProvider";
import { Cover } from "./Cover";
import { CoverArt } from "./CoverArt";
import { coverImage, onCoverFlagsChanged, setCoverUrls, setFlatCovers, sized } from "./coverImage";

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
  it("falls back to a flat tile colour (the name is the cover's own text layer)", () => {
    const art = coverImage("Pentiment", "1");
    setFlatCovers(true);
    const flat = coverImage("Pentiment", "1");
    expect(flat).not.toBe(art);
    expect(flat).toBe("linear-gradient(#15131f, #15131f)");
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

describe("smaller copies (art_thumbs.rs)", () => {
  const desk = (ui: React.ReactNode) => render(<DisplayProvider search="" ua="x" deck={false} applyToDocument={false}>{ui}</DisplayProvider>);

  it("a local cover asks for the width; wide art, remote covers and no width keep the full picture", () => {
    expect(sized("art://localhost/1_cover.jpg?v=1", 480)).toBe("art://localhost/1_cover.jpg?v=1&w=480");
    expect(sized("http://art.localhost/1_cover.jpg", 240)).toBe("http://art.localhost/1_cover.jpg?w=240");
    expect(sized("art://localhost/1_wide.jpg?v=1&fit=wide", 480)).toBe("art://localhost/1_wide.jpg?v=1&fit=wide");
    expect(sized("https://cdn.example/library_600x900.jpg", 480)).toBe("https://cdn.example/library_600x900.jpg");
    expect(sized("art://localhost/1_cover.jpg?v=1")).toBe("art://localhost/1_cover.jpg?v=1");
  });

  it("a cover asks for the width it is given and the original without one (the card header)", () => {
    setCoverUrls({ "1": "art://localhost/1_cover.jpg?v=1" });
    const src = (ui: React.ReactNode) => desk(ui).container.querySelector("img")!.getAttribute("src");
    expect(src(<Cover name="Pentiment" appid="1" thumb={480} />)).toBe("art://localhost/1_cover.jpg?v=1&w=480");
    expect(src(<CoverArt name="Pentiment" appid="1" width={240} />)).toBe("art://localhost/1_cover.jpg?v=1&w=240");
    expect(src(<Cover name="Pentiment" appid="1" width={92} />)).toBe("art://localhost/1_cover.jpg?v=1");
    expect(coverImage("Pentiment", "1", 240).startsWith('url("art://localhost/1_cover.jpg?v=1&w=240")')).toBe(true);
  });
});
