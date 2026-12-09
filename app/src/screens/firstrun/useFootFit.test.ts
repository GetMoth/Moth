import { afterEach, describe, expect, it } from "vitest";
import { lightingFit } from "./fieldLayout";
import { NO_NEED, footFit, grownNeed } from "./useFootFit";

describe("the lighting foot's measured fit", () => {
  it("steps the full foot down to the compact row while the page is narrower than its content, and the compact row to the stacked foot", () => {
    const need = { full: 1400, compact: 980 };
    expect(footFit(lightingFit(1366, 768), 1366, 768, need)).toBe("compact");
    expect(footFit(lightingFit(1400, 768), 1400, 768, need)).toBeUndefined();
    expect(footFit(lightingFit(960, 700), 960, 700, need)).toBe("narrow");
    expect(footFit(lightingFit(960, 500), 960, 500, need)).toBe("compact");
    expect(footFit(lightingFit(1239, 900), 1239, 900, NO_NEED)).toBe("compact");
    expect(footFit(lightingFit(800, 900), 800, 900, NO_NEED)).toBe("narrow");
  });

  it("only grows, so a layout dropped for spilling comes back only once the page is wider than its content, and never flips back and forth", () => {
    let need = NO_NEED;
    need = grownNeed(need, undefined, 1366, 30.2);
    expect(need).toEqual({ full: 1398, compact: 0 });
    expect(grownNeed(need, undefined, 1300, 20)).toBe(need);
    expect(grownNeed(need, "compact", 1300, 0)).toBe(need);
    expect(grownNeed(need, "narrow", 600, 300)).toBe(need);
    expect(grownNeed(need, "compact", 901, 1)).toBe(need);
    expect(grownNeed(need, "compact", 950, 12).compact).toBe(963);
    const content = 1210;
    const seen: (string | undefined)[] = [];
    need = NO_NEED;
    for (const w of [1240, 1300, 1366, 1400, 1420, 1500, 1400, 1300, 1420]) {
      for (let i = 0; i < 3; i++) {
        const fit = footFit(lightingFit(w, 800), w, 800, need);
        need = grownNeed(need, fit, w, fit === undefined ? content - (w - 192) : 0);
      }
      seen.push(footFit(lightingFit(w, 800), w, 800, need));
    }
    expect(seen).toEqual(["compact", "compact", "compact", "compact", undefined, undefined, "compact", "compact", undefined]);
  });
});

describe("the foot's sizes", () => {
  afterEach(() => {
    document.head.querySelector("style[data-test]")?.remove();
    document.body.replaceChildren();
    document.documentElement.removeAttribute("data-tv");
    document.documentElement.style.removeProperty("--ui-zoom");
  });

  const foot = async (fit: string | null, tv: boolean, zoom = 1) => {
    // @ts-expect-error node types are not part of the app build; vitest runs this file in node
    const { readFileSync } = (await import("node:fs")) as { readFileSync: (path: string, encoding: string) => string };
    document.head.querySelector("style[data-test]")?.remove();
    const style = document.createElement("style");
    style.dataset.test = "";
    style.textContent = ["firstrun-b", "firstrun-c"].map((f) => readFileSync(`src/styles/${f}.css`, "utf8")).join("\n");
    document.head.append(style);
    if (tv) document.documentElement.setAttribute("data-tv", "1");
    else document.documentElement.removeAttribute("data-tv");
    document.documentElement.style.setProperty("--ui-zoom", String(zoom));
    document.body.innerHTML = `<div class="fr-root" data-step="lighting"><div class="fr-lfoot"${fit ? ` data-fit="${fit}"` : ""}><div class="fr-counters"><div class="fr-counter"><span class="fr-counter-n">4.363 Std.</span><span class="fr-counter-l">gespielt</span></div></div><div class="fr-lside"><div class="fr-lactions"><button class="btn fr-quiet fr-back">Zurück</button></div></div></div></div>`;
    const css = (s: string) => getComputedStyle(document.querySelector(s)!);
    return { n: css(".fr-counter-n"), l: css(".fr-counter-l"), btn: css(".fr-back") };
  };

  it("keeps every counter's number and unit on one line in each layout, on a desktop and a TV", async () => {
    for (const tv of [false, true]) {
      for (const fit of [null, "compact", "narrow"]) {
        const { n } = await foot(fit, tv);
        expect(n.whiteSpace, `${fit} tv=${tv}`).toBe("nowrap");
      }
    }
  });

  it("on a TV or Deck the compact and stacked counters draw at least 48 real pixels and never below the compact 34px and compact labels get room for TV text", async () => {
    for (const fit of ["compact", "narrow"]) {
      expect((await foot(fit, true)).n.fontSize, fit).toBe("48px");
      expect((await foot(fit, true, 1.5)).n.fontSize, `${fit} zoom 1.5`).toBe("34px");
    }
    expect((await foot(null, true)).n.fontSize).toBe("56px");
    const tvCompact = await foot("compact", true);
    expect(tvCompact.l.maxWidth).not.toBe("190px");
    expect(tvCompact.l.fontSize).toBe("24px");
    expect((await foot("compact", true, 1.5)).l.fontSize).toBe("16px");
    const desk = await foot("compact", false);
    expect([desk.n.fontSize, desk.l.maxWidth]).toEqual(["34px", "190px"]);
  });

  it("the foot's buttons are 44px tall in the compact and stacked layouts, whatever the window, and keep their size in the full one", async () => {
    expect((await foot("compact", false)).btn.minHeight).toBe("44px");
    expect((await foot("narrow", false)).btn.minHeight).toBe("44px");
    expect((await foot(null, false)).btn.minHeight).not.toBe("44px");
  });
});
