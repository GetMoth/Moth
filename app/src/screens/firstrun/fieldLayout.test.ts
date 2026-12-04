import { describe, expect, it } from "vitest";
import type { FirstRunCoverLight } from "../../bindings/FirstRunCoverLight";
import { FIELD_DOM_MAX, WALL_SMALL, arrange, coverFilter, fieldCoverWidth, heroOf, inField, placeStable, shelfHeight, wallLayout, wallSlotAt, wallView } from "./fieldLayout";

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

  it("a 600-cover sample puts at most FIELD_DOM_MAX in the page and keeps the hero", () => {
    const covers = [c("top", 50), ...Array.from({ length: 599 }, (_, i) => c(`g${i}`, i % 3))];
    const shown = inField(arrange(covers, 56));
    expect(shown).toHaveLength(FIELD_DOM_MAX);
    expect(shown.some((x) => x.appid === "top")).toBe(true);
    expect(inField(covers.slice(0, 5))).toHaveLength(5);
  });
});

describe("the wall", () => {
  it("sizes covers to the library: 92px for a big one, larger as it shrinks, capped at 220px (250px below WALL_SMALL)", () => {
    expect(fieldCoverWidth(1250, 1440, 900)).toBe(92);
    expect(fieldCoverWidth(600, 1920, 1080)).toBe(92);
    const sixty = fieldCoverWidth(60, 1440, 900);
    expect(sixty).toBe(Math.round(Math.sqrt((1440 * 1.3 * 900 * 1.35) / (60 * 2.05))));
    expect(sixty).toBeGreaterThan(92);
    expect(fieldCoverWidth(31, 1440, 900)).toBeLessThanOrEqual(220);
    expect(fieldCoverWidth(WALL_SMALL, 3840, 2160)).toBe(220);
    expect(fieldCoverWidth(8, 3840, 2160)).toBe(250);
    expect(fieldCoverWidth(20, 1440, 900)).toBeGreaterThan(sixty);
    expect(fieldCoverWidth(0, 1440, 900)).toBe(250);
  });

  it("a big library fills the tilted field from the top-left, a small one is a centred grid", () => {
    const big = wallLayout(60, 1440, 900);
    expect(big.small).toBe(false);
    expect(big.cols).toBe(Math.round((1440 * 1.3) / (big.width * 1.17)));
    expect(big.top).toBeLessThanOrEqual(-60);
    expect(big.origin).not.toBeNull();
    expect(wallLayout(20, 1440, 900).origin).toBeNull();
    const small = wallLayout(20, 1440, 900);
    expect(small.small).toBe(true);
    const rows = Math.round((900 * 1.15) / (small.width * 1.755));
    expect(small.cols).toBe(Math.ceil(20 / rows));
    expect(small.left).toBeCloseTo((1440 - small.cols * small.width * 1.17) / 2);
    expect(wallLayout(8, 1440, 900).cols).toBeGreaterThanOrEqual(1);
    expect(wallLayout(0, 1440, 900).cols).toBe(1);
  });

  it("is recomputed for the window: a phone gets narrower columns of the 92px floor", () => {
    const phone = wallLayout(60, 412, 915);
    expect(phone.width).toBe(92);
    expect(phone.cols).toBe(Math.round((412 * 1.3) / (92 * 1.17)));
    expect(wallLayout(60, 1920, 1080).width).toBeGreaterThan(wallLayout(60, 1440, 900).width);
  });

  it("keeps every placed cover where it is: new covers fill new slots and the hero only lights up", () => {
    const first = [c("top", 50), ...Array.from({ length: 20 }, (_, i) => c(`g${i}`, i % 2 ? 5 : 0))];
    const placed = placeStable([], first, 9).map((x) => x.appid);
    expect(placed[9]).toBe("top");
    expect(placed).toEqual(arrange(first, 9).map((x) => x.appid));
    const more = [c("new-top", 400), ...first, ...Array.from({ length: 15 }, (_, i) => c(`n${i}`, 1))];
    const next = placeStable(placed, more, 9).map((x) => x.appid);
    expect(next.slice(0, placed.length)).toEqual(placed);
    expect(next).toHaveLength(more.length);
    expect(new Set(next).size).toBe(more.length);
    expect(heroOf(more)?.appid).toBe("new-top");
    expect(placeStable(next, more, 9).map((x) => x.appid)).toEqual(next);
    const fewer = placeStable(next, more.filter((x) => x.appid !== "g3"), 9).map((x) => x.appid);
    expect(fewer).toEqual(next.filter((id) => id !== "g3"));
  });

  it("a hero that arrives after the wall is full trades places with the cover at heroAt, so it is drawn", () => {
    const first = Array.from({ length: FIELD_DOM_MAX + 20 }, (_, i) => c(`g${i}`, 0));
    const placed = placeStable([], first, 56).map((x) => x.appid);
    const more = [c("late-top", 900), ...first];
    const next = placeStable(placed, more, 56).map((x) => x.appid);
    expect(next[56]).toBe("late-top");
    expect(inField(placeStable(placed, more, 56)).some((x) => x.appid === "late-top")).toBe(true);
    expect(next.indexOf(placed[56]!)).toBe(placed.length);
    expect(new Set(next).size).toBe(more.length);
    expect(placeStable(next, more, 56).map((x) => x.appid)).toEqual(next);
  });

  const screens = [
    ["1440x900", 1440, 900],
    ["phone 412x915", 412, 915],
    ["TV 1920x1080", 1920, 1080],
  ] as const;

  for (const [name, w, h] of screens)
    for (const n of [60, 300, 1250])
      for (const rtl of [false, true])
        it(`${n} covers on ${name}${rtl ? " right-to-left" : ""}: the hero slot is in view all through the drift`, () => {
          const drawn = Math.min(n, FIELD_DOM_MAX);
          const at = wallLayout(drawn, w, h);
          const { heroAt, shown } = wallView(n, w, h, rtl);
          expect(heroAt).toBeLessThan(drawn);
          expect(shown(heroAt)).toBe(true);
          const { x, y } = wallSlotAt(at, heroAt, w, rtl);
          const cw = at.width;
          expect(x - cw / 2 - cw * 0.9).toBeGreaterThanOrEqual(0);
          expect(x + cw / 2).toBeLessThanOrEqual(w);
          expect(y - cw * 0.75 - cw * 0.5).toBeGreaterThanOrEqual(0);
          expect(y + cw * 0.75).toBeLessThanOrEqual(h);
          expect(y).toBeGreaterThan(h * 0.2);
          expect(y).toBeLessThan(h * 0.6);
        });

  it("a big wall's top edge crosses the window's left side 60px above it, however tall the grid", () => {
    for (const [, w, h] of screens)
      for (const n of [40, 60, 260]) {
        const at = wallLayout(n, w, h);
        const a = wallSlotAt(at, 0, w);
        const b = wallSlotAt(at, 1, w);
        const slope = (b.y - a.y) / (b.x - a.x);
        const topAtZero = a.y - at.width * 0.75 / Math.cos((7 * Math.PI) / 180) - a.x * slope;
        expect(topAtZero).toBeGreaterThan(-75);
        expect(topAtZero).toBeLessThan(-45);
      }
  });

  it("a hero whose slot drifted off the screen as the wall grew trades into the hero slot", () => {
    const first = [c("top", 90), ...Array.from({ length: 9 }, (_, i) => c(`g${i}`, 0))];
    const placed = placeStable([], first, wallView(10, 1440, 900).heroAt).map((x) => x.appid);
    const more = [...first, ...Array.from({ length: 290 }, (_, i) => c(`n${i}`, 0))];
    const big = wallView(more.length, 1440, 900);
    expect(big.shown(placed.indexOf("top"))).toBe(false);
    const next = placeStable(placed, more, big.heroAt, big.shown).map((x) => x.appid);
    expect(next[big.heroAt]).toBe("top");
    expect(placeStable(next, more, big.heroAt, big.shown).map((x) => x.appid)).toEqual(next);
  });
});
