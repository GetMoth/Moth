import { describe, expect, it } from "vitest";
import { ART_COLORS, NIGHT_ART, art, artColour, artColors, artHash, artInitials, artLayers, artLines, artStyle, artSvg, flatArt } from "./art";

describe("art hash", () => {
  it("matches h = h*31 + code from 7, unsigned 32-bit", () => {
    expect(artHash("")).toBe(7);
    expect(artHash("a")).toBe(7 * 31 + 97);
    expect(artHash("Hades")).toBe(((((7 * 31 + 72) * 31 + 97) * 31 + 100) * 31 + 101) * 31 + 115);
    expect(artHash("A very long game title that overflows 32 bits")).toBeLessThan(2 ** 32);
  });

  it("is deterministic", () => {
    expect(artHash("Hollow Knight")).toBe(artHash("Hollow Knight"));
  });
});

describe("art style and colours", () => {
  it("picks (h >> 3) % 4 and ARTC[h % 6]", () => {
    for (const name of ["Hades", "Hollow Knight", "Celeste", "Stardew Valley", "Outer Wilds", "Disco Elysium"]) {
      const h = artHash(name);
      expect(artStyle(name)).toBe((h >> 3) % 4);
      expect(artColors(name)).toBe(ART_COLORS[h % 6]);
    }
  });

  it("reaches all four styles across a spread of names", () => {
    const seen = new Set<number>();
    for (let i = 0; i < 40; i++) seen.add(artStyle("Game " + i));
    expect(seen.size).toBe(4);
  });
});

describe("art lines", () => {
  it("breaks at about 11 characters and keeps at most four lines", () => {
    expect(artLines("Hollow Knight")).toEqual(["Hollow", "Knight"]);
    expect(artLines("Sid Meier's Civilization VI: Gathering Storm Expansion Pack Edition").length).toBe(4);
  });
});

describe("art svg", () => {
  it("renders every style as a 600x900 svg with the uppercased title", () => {
    const names = Array.from({ length: 40 }, (_, i) => "Game " + i);
    const styles = new Set<number>();
    for (const name of names) {
      styles.add(artStyle(name));
      const svg = artSvg(name);
      expect(svg.startsWith("<svg")).toBe(true);
      expect(svg.endsWith("</svg>")).toBe(true);
      expect(svg).toContain("viewBox='0 0 600 900'");
      expect(svg).toContain(name.toUpperCase());
    }
    expect(styles.size).toBe(4);
  });

  it("strips characters that break the svg and expands ampersands", () => {
    const svg = artSvg("Tom & <Jerry> \"50%\" #1");
    expect(svg).toContain("TOM and");
    expect(svg).not.toContain("<Jerry>");
    expect(svg).not.toContain("50%");
  });


  it("takes initials by code point, so emoji and astral letters never leave half a pair", () => {
    const names = ["Party \u{1F389} Time", "Ys \u{1D54F} Saga", "\u{1F389}\u{1F389}", "\u{1D54F}"];
    for (let i = 0; i < 400; i++) names.push("Party \u{1F389} Time " + i, "Ys \u{1D54F} Saga " + i);
    for (const name of names) {
      expect(() => art(name)).not.toThrow();
      expect(() => encodeURIComponent(artSvg(name))).not.toThrow();
    }
  });

  it("draws the whole emoji as the style 2 initial", () => {
    let name = "";
    for (let i = 0; !name; i++) if (artStyle("\u{1F389} Time " + i) === 2) name = "\u{1F389} Time " + i;
    expect(artSvg(name)).toContain(">\u{1F389}T<");
  });
});

describe("art as CSS layers", () => {
  // One name per drawn style (0, 1, 2, then 3 and the negative values the drawing treats as 3).
  const names = ["Celeste", "Thief", "Hades", "Gris", "Outer Wilds", "Dredge", "Hitman"];
  const drawn = (name: string) => ([0, 1, 2].includes(artStyle(name)) ? artStyle(name) : 3);

  it("draws every style with gradients only: no image document, no url, the game's colour in it", () => {
    const styles = new Set<number>();
    for (const name of names) {
      styles.add(drawn(name));
      const css = art(name);
      expect(css).not.toContain("url(");
      expect(css).not.toContain("svg");
      expect(css).toMatch(/^(repeating-)?(linear|radial)-gradient\(/);
      expect(css).toContain(artColors(name)[0]);
    }
    expect(styles.size).toBe(4);
  });

  it("is cached per name and palette", () => {
    const a = art("Hades");
    expect(art("Hades")).toBe(a);
    expect(a).toBe(artLayers("Hades", NIGHT_ART));
  });

  it("keeps the svg's shapes per style: the glow, the split band, the rings and the stripes", () => {
    const of = (style: number) => names.find((n) => drawn(n) === style)!;
    expect(art(of(0))).toContain("radial-gradient(80% 80% at 50% 30%");
    expect(art(of(1))).toContain("57.778%");
    expect(art(of(2)).match(/color-mix\(/g)!.length).toBe(6);
    expect(art(of(3))).toContain("color-mix(in srgb, #0b0a14 55%, transparent)");
  });

  it("lets only plain colours from a pack into the style", () => {
    expect(artColour("#1a1240")).toBe("#1a1240");
    expect(artColour("rgb(10, 20, 30)")).toBe("rgb(10, 20, 30)");
    expect(artColour("red) , url(https://example.com/x.png")).toBe("transparent");
    expect(artColour("url(x)")).toBe("transparent");
    const pal = { ...NIGHT_ART, pairs: [["url(https://example.com/a)", "#000000"]] as const, flat: "x;y" };
    expect(artLayers("Hades", pal)).not.toContain("url(");
    expect(flatArt(pal)).toBe("linear-gradient(transparent, transparent)");
  });

  it("takes the style 2 initials by code point", () => {
    expect(artInitials("Hollow Knight")).toBe("HK");
    expect(artInitials("\u{1F389} Time")).toBe("\u{1F389}T");
  });
});
