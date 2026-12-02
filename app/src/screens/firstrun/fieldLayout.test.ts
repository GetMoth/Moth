import { describe, expect, it } from "vitest";
import type { FirstRunCoverLight } from "../../bindings/FirstRunCoverLight";
import { FIELD_DOM_MAX, arrange, coverFilter, heroOf, inField, parseCounter, shelfHeight } from "./fieldLayout";

const c = (appid: string, hours: number): FirstRunCoverLight => ({ appid, name: `Game ${appid}`, hours, lit: hours > 0, brightness: hours > 0 ? 0.8 : 0.62, hours_label: `${hours}h` });

describe("cover field", () => {
  it("the hero is the first cover with hours, and arrange keeps every cover once with the hero where asked", () => {
    const covers = [c("top", 50), ...Array.from({ length: 30 }, (_, i) => c(`g${i}`, i % 2 ? 5 : 0))];
    expect(heroOf(covers)?.appid).toBe("top");
    const out = arrange(covers, 7);
    expect(out).toHaveLength(31);
    expect(out[7]?.appid).toBe("top");
    expect(new Set(out.map((x) => x.appid)).size).toBe(31);
    expect(arrange(covers, 7).map((x) => x.appid)).toEqual(out.map((x) => x.appid));
    expect(heroOf([c("a", 0)])).toBeNull();
    expect(arrange([c("a", 0), c("b", 0)]).map((x) => x.appid).sort()).toEqual(["a", "b"]);
  });

  it("brightness is the view's, and a game never played also loses colour", () => {
    expect(coverFilter(c("a", 10))).toBe("brightness(0.8)");
    expect(coverFilter(c("b", 0))).toBe("brightness(0.62) saturate(0.55)");
  });

  it("a shelf cover is never shorter than 55% of the tallest", () => {
    expect(shelfHeight(96, 96, 330)).toBe(330);
    expect(shelfHeight(0, 96, 330)).toBe(182);
    expect(shelfHeight(48, 96, 330)).toBeGreaterThan(182);
    expect(shelfHeight(5, 0, 330)).toBe(182);
  });

  it("a counter splits its number, unit and words", () => {
    expect(parseCounter("1,250 games, each counted once")).toEqual({ to: 1250, suffix: "", label: "games, each counted once" });
    expect(parseCounter("4,363h played, from your stores, before Moth")).toEqual({ to: 4363, suffix: "h", label: "played, from your stores, before Moth" });
    expect(parseCounter("No numbers")).toEqual({ to: null, suffix: "", label: "No numbers" });
  });

  it("a 600-cover sample puts at most FIELD_DOM_MAX in the page and keeps the hero", () => {
    const covers = [c("top", 50), ...Array.from({ length: 599 }, (_, i) => c(`g${i}`, i % 3))];
    const shown = inField(arrange(covers, 56));
    expect(shown).toHaveLength(FIELD_DOM_MAX);
    expect(shown.some((x) => x.appid === "top")).toBe(true);
    expect(inField(covers.slice(0, 5))).toHaveLength(5);
  });
});
