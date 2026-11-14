import { describe, expect, it } from "vitest";
import { ART_COLORS, art, artColors, artHash, artLines, artStyle, artSvg } from "./art";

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

  it("caches the data url", () => {
    const a = art("Hades");
    expect(a.startsWith('url("data:image/svg+xml,')).toBe(true);
    expect(art("Hades")).toBe(a);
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
