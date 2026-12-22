import { describe, expect, it } from "vitest";
import { BEFORE_MOTH_BACKGROUND, BRANDS, brandColor, brandIdOf, brandInitial, brandLabel, brandOf, logoUrl, orderStores, storeBarLabel, type LogoName } from "./brands";

describe("brand map", () => {
  it("uses the ALIGNMENT 1.3 colours", () => {
    const want = { pc: "#ffb347", steam_deck: "#66c0f4", switch: "#f2716b", playstation: "#6b95f2", xbox: "#5dc21e", android: "#c9d2e3", google_play: "#c9d2e3", steam: "#66c0f4", gog: "#b07ce0", epic: "#e9e4f5", manual: "#6d6786", before_moth: "#c3aeff" };
    for (const [id, c] of Object.entries(want)) expect(brandColor(id), id).toBe(id === "pc" ? `var(--brand-pc, ${c})` : id === "epic" ? `var(--brand-epic, ${c})` : id === "manual" ? `var(--brand-manual, ${c})` : c);
    expect(BEFORE_MOTH_BACKGROUND).toBe("repeating-linear-gradient(135deg,rgba(195,174,255,.55) 0 3px,rgba(195,174,255,.15) 3px 7px)");
  });

  it("keeps green for Xbox alone", () => {
    expect(Object.entries(BRANDS).filter(([, b]) => b.color === "#5dc21e").map(([id]) => id)).toEqual(["xbox"]);
  });

  it("resolves every id the Rust side emits for devices, stores and logos", () => {
    const logos = ["pc", "steam_deck", "android", "switch", "playstation", "xbox", "generic"];
    const stores = ["steam", "gog", "epic", "google_play", "itch", "xbox", "manual", "local"];
    const deviceNames = ["PC", "Steam Deck", "Phone", "Switch", "Xbox Series X", "PS5", "PS4", "PS3", "PS5 Pro"];
    const storeNames = ["Steam", "GOG", "Epic", "Google Play", "itch.io", "Xbox", "PlayStation", "Nintendo", "Logged by hand", "Before Moth"];
    for (const k of [...logos, ...stores, ...deviceNames, ...storeNames]) expect(brandOf(k).id, k).toBeDefined();
    expect(brandIdOf("PS4")).toBe("playstation");
    expect(brandIdOf("PS3")).toBe("playstation");
    expect(brandIdOf("Nintendo")).toBe("switch");
    expect(brandIdOf("googleplay")).toBe("google_play");
  });

  it("falls back to a neutral tile with the initial for stores without a mark", () => {
    for (const name of ["Heroic", "Lutris", "HoYoverse", "Local", "Unknown device"]) {
      const b = brandOf(name);
      expect(b.logo, name).toBeNull();
      expect(b.color, name).toBe("#857f9d");
      expect(brandLabel(name)).toBe(name);
      expect(brandInitial(name)).toBe(name[0]!.toUpperCase());
    }
  });

  it("has a bundled local file for every logo and no stray files", () => {
    const names = Object.values(BRANDS).map((b) => b.logo).filter((l): l is LogoName => l !== null);
    const files = Object.keys(import.meta.glob("./logos/*.svg", { query: "?url", eager: true })).map((f) => f.replace("./logos/", "").replace(".svg", ""));
    for (const n of names) expect(files, n).toContain(n);
    for (const f of files) expect(["windows", "steam", "steamdeck", "switch", "playstation", "xbox", "gog", "epic", "android", "google-play", "hand", "generic"], f).toContain(f);
    for (const n of names) expect(logoUrl(n), n).not.toMatch(/^https?:/);
  });

  it("orders library store logos Steam, GOG, Epic, Xbox, PlayStation, Google Play, then the rest", () => {
    expect(orderStores(["itch.io", "Google Play", "PlayStation", "Epic", "Xbox", "GOG", "Steam", "Nintendo"])).toEqual(["Steam", "GOG", "Epic", "Xbox", "PlayStation", "Google Play", "itch.io", "Nintendo"]);
  });

  it("names the store bar", () => {
    expect(storeBarLabel(["Steam", "GOG"])).toBe("On Steam · GOG");
  });
});
