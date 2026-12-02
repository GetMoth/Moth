import { render, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { ApiContext } from "../api";
import { unavailableApi } from "../api/unavailable";
import { DisplayProvider } from "./DisplayProvider";
import { detectTv, pickNext, tvScale } from "./tv";
import { headerNeeds, layoutFor, mainPad } from "./layout";

const DESKTOP_UA = "Mozilla/5.0 (X11; Linux x86_64) Chrome/130";

describe("TV detection", () => {
  it.each(["PlayStation 5", "Mozilla/5.0 (Xbox One)", "SMART-TV", "Tizen 6.5", "Web0S", "webOS.TV", "BRAVIA 4K", "AFTMM", "CrKey", "Android TV", "GoogleTV", "HbbTV/1.5", "NetCast", "Roku/DVP"])("matches %s", (ua) => {
    expect(detectTv("auto", ua, "")).toBe(true);
  });

  it("leaves a desktop browser alone", () => {
    expect(detectTv("auto", DESKTOP_UA, "")).toBe(false);
  });

  it("?tv=1 forces TV", () => {
    expect(detectTv("auto", DESKTOP_UA, "?tv=1")).toBe(true);
    expect(detectTv("auto", DESKTOP_UA, "?a=b&tv=1")).toBe(true);
    expect(detectTv("auto", DESKTOP_UA, "?tv=0")).toBe(false);
  });

  it("the Settings override wins over both", () => {
    expect(detectTv("tv", DESKTOP_UA, "")).toBe(true);
    expect(detectTv("desktop", "Roku", "?tv=1")).toBe(false);
  });

  it("scales by max(1.25, min(2, w/1280)) x text scale", () => {
    expect(tvScale(1024)).toBe(1.25);
    expect(tvScale(1920)).toBe(1.5);
    expect(tvScale(5000)).toBe(2);
    expect(tvScale(1920, 1.12)).toBe(1.68);
  });

  it("a Steam Deck is a TV-mode device unless the setting says desktop", () => {
    expect(detectTv("auto", DESKTOP_UA, "", true)).toBe(true);
    expect(detectTv("desktop", DESKTOP_UA, "", true)).toBe(false);
    expect(detectTv("auto", DESKTOP_UA, "", false)).toBe(false);
  });

  it("the Deck is the TV layout at 0.75: 1280 wide is 1.125, not the TV floor of 1.25", () => {
    expect(tvScale(1280, 1, true)).toBe(1.13);
    expect(tvScale(1280, 1, true)).toBeLessThan(tvScale(1280));
    expect(tvScale(1280, 1, true)).toBeCloseTo(tvScale(1920) * 0.75, 1);
    expect(tvScale(1280, 1.12, true)).toBe(1.26);
    expect(tvScale(1920, 1, true)).toBe(1.69);
    expect(tvScale(1920)).toBe(1.5);
  });

  it("DisplayProvider applies the Deck scale", () => {
    const wide = window.innerWidth;
    const { unmount } = render(<DisplayProvider deck ua={DESKTOP_UA}>x</DisplayProvider>);
    expect(document.documentElement.getAttribute("data-tv")).toBe("1");
    expect(document.documentElement.getAttribute("data-deck")).toBe("1");
    expect(document.documentElement.style.getPropertyValue("--ui-zoom")).toBe(String(tvScale(wide, 1, true)));
    unmount();
    expect(document.documentElement.getAttribute("data-deck")).toBeNull();
  });

  it("DisplayProvider asks the backend whether this is a Deck", async () => {
    const api = { ...unavailableApi, getPlatformHints: () => Promise.resolve({ deck: true, game_mode: false, on_battery: null, phone: false }) };
    const { unmount } = render(
      <ApiContext.Provider value={api}>
        <DisplayProvider ua={DESKTOP_UA}>x</DisplayProvider>
      </ApiContext.Provider>,
    );
    expect(document.documentElement.hasAttribute("data-tv")).toBe(false);
    await waitFor(() => expect(document.documentElement.getAttribute("data-tv")).toBe("1"));
    unmount();
  });

  it("DisplayProvider marks the document and sets the zoom", () => {
    const { unmount } = render(<DisplayProvider search="?tv=1" ua={DESKTOP_UA}>x</DisplayProvider>);
    expect(document.documentElement.getAttribute("data-tv")).toBe("1");
    expect(document.documentElement.style.getPropertyValue("--ui-zoom")).toBe(String(tvScale(window.innerWidth)));
    unmount();
    expect(document.documentElement.hasAttribute("data-tv")).toBe(false);
  });
});

describe("spatial navigation scoring", () => {
  const box = (x: number, y: number) => ({ x, y, w: 10, h: 10 });

  it("picks the nearest candidate along the direction", () => {
    const from = box(100, 100);
    expect(pickNext(from, [box(200, 100), box(130, 100)], [1, 0])).toBe(1);
    expect(pickNext(from, [box(100, 50), box(100, 300)], [0, 1])).toBe(1);
  });

  it("ignores candidates 2px or less along the direction", () => {
    expect(pickNext(box(100, 100), [box(102, 100), box(50, 100)], [1, 0])).toBe(-1);
  });

  it("weighs the cross-axis by 2.2", () => {
    const from = box(100, 100);
    expect(pickNext(from, [box(160, 100), box(130, 120)], [1, 0])).toBe(0);
  });

  it("does not jump from the end of a row to something far down and to the right", () => {
    const last = box(600, 100);
    expect(pickNext(last, [box(900, 700)], [1, 0])).toBe(-1);
    expect(pickNext(last, [box(900, 700), box(700, 100)], [1, 0])).toBe(1);
  });

  it("accepts a candidate right at the edge of the 50 degree cone and refuses one just outside", () => {
    const from = box(100, 100);
    expect(pickNext(from, [box(200, 215)], [1, 0])).toBe(0);
    expect(pickNext(from, [box(200, 226)], [1, 0])).toBe(-1);
    expect(pickNext(from, [box(200, 160)], [1, 0])).toBe(0);
    expect(pickNext(from, [box(160, 200)], [0, 1])).toBe(0);
    expect(pickNext(from, [box(230, 200)], [0, 1])).toBe(-1);
  });

  it("keeps a wide box reachable when it shares the mover's column", () => {
    const from = { x: 100, y: 100, w: 10, h: 10 };
    const bar = { x: 0, y: 600, w: 1000, h: 60 };
    expect(pickNext(from, [bar], [0, 1])).toBe(0);
  });

  it("reaches every box of a grid by some direction from its neighbours", () => {
    const grid = Array.from({ length: 12 }, (_, i) => box((i % 4) * 100, Math.floor(i / 4) * 100));
    for (let i = 0; i < grid.length; i++) {
      const others = grid.filter((_, j) => j !== i);
      const moves = ([[1, 0], [-1, 0], [0, 1], [0, -1]] as const).map((d) => pickNext(grid[i]!, others, d)).filter((k) => k >= 0);
      expect(moves.length, `box ${i}`).toBeGreaterThanOrEqual(2);
    }
  });
});

describe("layout", () => {
  it("follows 7.3 and 7.6", () => {
    expect(layoutFor(719).mobile).toBe(true);
    expect(layoutFor(720).mobile).toBe(false);
    expect(layoutFor(1100).wordmark).toBe(true);
    expect(layoutFor(1180).desk).toBe(true);
    expect(layoutFor(1799).mainMax).toBe("1480px");
    expect(layoutFor(1800).mainMax).toBe("1656px");
    expect(layoutFor(3200).mainMax).toBe("2944px");
    expect(layoutFor(3440).mainMax).toBe("3165px");
    expect(layoutFor(2000).twoCol).toBe(true);
  });

  it("collapses header labels in order when the live pill needs room", () => {
    expect(layoutFor(1280, true)).toMatchObject({ pillWide: true, search: true, gear: true });
    expect(layoutFor(900, true)).toMatchObject({ pillWide: false, search: true });
    expect(layoutFor(800, true)).toMatchObject({ pillWide: false, search: true, gear: true });
    expect(layoutFor(720, true)).toMatchObject({ pillWide: false, search: false, gear: false });
    expect(layoutFor(720, false)).toMatchObject({ search: true, gear: true });
    for (const w of [720, 760, 800, 900, 1100, 1240, 1280]) {
      const l = layoutFor(w, true);
      expect(headerNeeds(l, true)).toBeLessThanOrEqual(w - 2 * mainPad(w));
    }
  });
});
