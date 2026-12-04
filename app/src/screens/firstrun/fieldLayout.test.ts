import { describe, expect, it } from "vitest";
import type { FirstRunCoverLight } from "../../bindings/FirstRunCoverLight";
import { FIELD_DOM_MAX, WALL_SMALL, arrange, coverFilter, fieldCoverWidth, heroOf, inField, lightingFit, placeStable, shelfHeight, sweptBox, wallLayout, wallSlotAt, wallView, type Box } from "./fieldLayout";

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
    ["desktop 1920x1080", 1920, 1080],
  ] as const;

  // The title with the import bar, the counters, the store chips and the buttons, in page pixels, measured in Chromium on the "usual" first
  // run (scratchpad measure: relative to .fr-lwrap, as useBoxesOver reads them). A zoomed page is its size divided by --ui-zoom.
  const pages: readonly (readonly [string, number, number, readonly (readonly [number, number, number, number])[]])[] = [
    ["1440x900", 1440, 900, [[96, 72, 507, 198], [96, 749, 855, 836], [1077, 764, 1344, 778], [1121, 792, 1344, 836]]],
    ["1280x720", 1280, 720, [[96, 72, 507, 198], [96, 549, 847, 656], [919, 562, 1184, 598], [961, 612, 1184, 656]]],
    ["1280x600", 1280, 600, [[96, 72, 507, 198], [96, 429, 847, 536], [919, 442, 1184, 478], [961, 492, 1184, 536]]],
    ["1024x640", 1024, 640, [[24, 20, 435, 122], [24, 550, 551, 624], [733, 556, 1000, 570], [777, 580, 1000, 624]]],
    ["960x600", 960, 600, [[24, 20, 435, 122], [24, 510, 551, 584], [669, 516, 936, 530], [713, 540, 936, 584]]],
    ["1366x768 at text size 1.25", 1093, 614, [[24, 20, 435, 122], [24, 525, 553, 598], [797, 530, 1069, 544], [849, 554, 1069, 598]]],
    ["1280x720 at text size 1.25", 1024, 576, [[24, 20, 435, 122], [24, 486, 553, 560], [728, 492, 1000, 506], [780, 516, 1000, 560]]],
    ["TV (1280x720 page)", 1280, 720, [[64, 64, 479, 190], [64, 555, 818, 636], [893, 563, 1216, 579], [968, 593, 1216, 636]]],
    ["phone 412x915", 412, 915, [[24, 32, 359, 152], [24, 658, 388, 803], [24, 823, 388, 837], [24, 851, 388, 891]]],
    ["phone sideways 915x412", 915, 412, [[24, 20, 435, 122], [24, 322, 551, 396], [624, 328, 891, 342], [668, 352, 891, 396]]],
    ["800x360", 800, 360, [[24, 20, 359, 116], [24, 270, 507, 344], [531, 254, 776, 290], [553, 300, 776, 344]]],
    ["2560x1080", 2560, 1080, [[96, 72, 507, 198], [96, 929, 855, 1016], [2197, 944, 2464, 958], [2241, 972, 2464, 1016]]],
  ];
  const CROWDED = new Set(["30 1280x600", "35 1280x600", "30 800x360", "35 800x360", "60 800x360", "300 800x360", "1250 800x360"]);
  const CHIPS = 2;

  for (const [name, w, h, measured] of pages)
    it(`on ${name} the title, counters, chips and buttons are measured inside the window and apart`, () => {
      for (const [left, top, right, bottom] of measured) {
        expect(left).toBeGreaterThanOrEqual(0);
        expect(top).toBeGreaterThanOrEqual(0);
        expect(right).toBeLessThanOrEqual(w);
        expect(bottom).toBeLessThanOrEqual(h);
      }
      const [head, ...foot] = measured;
      for (const [left, top, right, bottom] of foot) expect(right <= head![0] || left >= head![2] || bottom <= head![1] || top >= head![3]).toBe(true);
    });

  const toBox = ([left, top, right, bottom]: readonly [number, number, number, number], w: number, rtl: boolean): Box =>
    rtl ? { left: w - right, top, right: w - left, bottom } : { left, top, right, bottom };
  const avoidOf = (measured: readonly (readonly [number, number, number, number])[], w: number, rtl: boolean): Box[] =>
    measured.map((b, i) => (i === CHIPS ? { ...toBox(b, w, rtl), weight: 0.25 } : toBox(b, w, rtl)));

  for (const [name, w, h, measured] of pages)
    for (const n of [30, 35, 60, 300, 1250])
      for (const rtl of [false, true])
        it(`${n} covers on ${name}${rtl ? " right-to-left" : ""}: the hero stays in the window and clear of the text all through the drift`, () => {
          const drawn = Math.min(n, FIELD_DOM_MAX);
          const at = wallLayout(drawn, w, h);
          const avoid = avoidOf(measured, w, rtl);
          const { heroAt, shown } = wallView(n, w, h, rtl, avoid);
          expect(heroAt).toBeLessThan(drawn);
          expect(shown(heroAt)).toBe(true);
          const b = sweptBox(at, heroAt, w, rtl);
          expect(b.left).toBeGreaterThanOrEqual(0);
          expect(b.top).toBeGreaterThanOrEqual(0);
          expect(b.right).toBeLessThanOrEqual(w);
          expect(b.bottom).toBeLessThanOrEqual(h);
          if (CROWDED.has(`${n} ${name}`)) {
            const area = avoid.map((a) => Math.max(0, Math.min(b.right, a.right) - Math.max(b.left, a.left)) * Math.max(0, Math.min(b.bottom, a.bottom) - Math.max(b.top, a.top)));
            expect(area[0]).toBe(0);
            for (const i of [1, 3]) expect(area[i]!).toBeLessThanOrEqual(area[CHIPS]!);
            return;
          }
          for (const a of avoid) expect(b.right <= a.left || b.left >= a.right || b.bottom <= a.top || b.top >= a.bottom).toBe(true);
          const others = Array.from({ length: drawn }, (_, i) => i).filter((i) => i !== heroAt && shown(i));
          for (const i of others) {
            const o = sweptBox(at, i, w, rtl);
            for (const a of avoid) expect(o.right <= a.left || o.left >= a.right || o.bottom <= a.top || o.top >= a.bottom).toBe(true);
          }
        });

  for (const [name, w, h] of screens)
    for (const n of [60, 300, 1250])
      for (const rtl of [false, true])
        it(`${n} covers on ${name}${rtl ? " right-to-left" : ""}: before the text is measured the hero sits under the title's height, in view all through the drift`, () => {
          const drawn = Math.min(n, FIELD_DOM_MAX);
          const at = wallLayout(drawn, w, h);
          const { heroAt, shown } = wallView(n, w, h, rtl);
          expect(shown(heroAt)).toBe(true);
          const b = sweptBox(at, heroAt, w, rtl);
          expect(b.left).toBeGreaterThanOrEqual(0);
          expect(b.right).toBeLessThanOrEqual(w);
          expect(b.top).toBeGreaterThanOrEqual(0);
          expect(b.bottom).toBeLessThanOrEqual(h);
          const { y } = wallSlotAt(at, heroAt, w, rtl);
          expect(y).toBeGreaterThan(h * 0.2);
          expect(y).toBeLessThan(h * 0.6);
        });

  it("a hero placed before the text was measured trades into a clear slot once it is", () => {
    const covers = [c("top", 90), ...Array.from({ length: 299 }, (_, i) => c(`g${i}`, 0))];
    const placed = placeStable([], covers, wallView(300, 1280, 600).heroAt).map((x) => x.appid);
    const avoid = pages.find(([name]) => name === "1280x600")![3].map((b) => toBox(b, 1280, false));
    const clear = wallView(300, 1280, 600, false, avoid);
    expect(clear.shown(placed.indexOf("top"))).toBe(false);
    const next = placeStable(placed, covers, clear.heroAt, clear.shown).map((x) => x.appid);
    expect(next.indexOf("top")).toBe(clear.heroAt);
  });

  it("with no clear slot the hero takes the slot the text covers least, never one off the window", () => {
    const w = 800;
    const h = 400;
    const avoid: Box[] = [{ left: 0, top: 0, right: w, bottom: 150 }, { left: 0, top: 260, right: w, bottom: h }];
    const at = wallLayout(260, w, h);
    const { heroAt, shown } = wallView(1250, w, h, false, avoid);
    expect(shown(heroAt)).toBe(true);
    const b = sweptBox(at, heroAt, w);
    expect(b.left).toBeGreaterThanOrEqual(0);
    expect(b.right).toBeLessThanOrEqual(w);
  });

  it("the foot is full from 1240 page pixels wide, one compact row on a short or middling page and stacked on a narrow one", () => {
    expect(lightingFit(1440, 900)).toBeUndefined();
    expect(lightingFit(1240, 521)).toBeUndefined();
    expect(lightingFit(1239, 900)).toBe("compact");
    expect(lightingFit(901, 600)).toBe("compact");
    expect(lightingFit(1440, 520)).toBe("compact");
    expect(lightingFit(800, 360)).toBe("compact");
    expect(lightingFit(900, 600)).toBe("narrow");
    expect(lightingFit(412, 915)).toBe("narrow");
    expect(lightingFit(1366 / 1.25, 768 / 1.25)).toBe("compact");
  });

  it("with no clear slot the hero would rather pass under a light box (the store chips) than a full one", () => {
    const w = 800;
    const h = 400;
    const bands = (weight: number): Box[] => [{ left: 0, top: 0, right: w, bottom: 150 }, { left: 0, top: 260, right: w, bottom: h, weight }];
    const at = wallLayout(260, w, h);
    const underTop = (weight: number) => {
      const b = sweptBox(at, wallView(1250, w, h, false, bands(weight)).heroAt, w);
      return Math.max(0, Math.min(b.bottom, 150 + 16) - b.top);
    };
    expect(underTop(0.25)).toBeLessThan(underTop(1));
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
