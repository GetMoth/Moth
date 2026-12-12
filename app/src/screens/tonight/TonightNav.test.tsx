import { act, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { forgetFocus } from "../../shell/focusMemory";
import { renderTv } from "./tvHarness";

const ROW_Y: Record<string, number> = { chips: 20, hero: 100, pick: 400, head: 700, up: 800 };
let planRow = false;
let stacked = false;
const realRect = HTMLElement.prototype.getBoundingClientRect;

function rowOf(el: HTMLElement): { row: string; i: number } | null {
  const chips = el.closest('[role="radiogroup"][aria-label="Time you have today"]');
  if (chips) return { row: "chips", i: Array.from(chips.querySelectorAll("input")).indexOf(el as HTMLInputElement) };
  const key = el.getAttribute("data-focus-key");
  if (key) {
    const slot = key.split(":")[0]!;
    const same = Array.from(document.querySelectorAll(`[data-focus-key^="${slot}:"]`));
    return { row: slot, i: same.indexOf(el) };
  }
  const section = el.closest('section[data-section="up-next"]');
  if (section && !el.closest('[role="list"]')) return { row: "head", i: Array.from(section.querySelectorAll("button")).indexOf(el as HTMLButtonElement) };
  return null;
}

const box = (left: number, top: number) => ({ left, top, width: 60, height: 60, right: left + 60, bottom: top + 60, x: left, y: top, toJSON: () => ({}) }) as DOMRect;

/** jsdom has no layout: give each row a y and each stop in it an x so the pad's column logic has something to measure. Hero buttons sit on the left, picks spread wider, covers wider still. */
function fakeLayout() {
  const gap: Record<string, number> = { chips: 200, hero: 260, pick: 600, head: 300, up: 330 };
  HTMLElement.prototype.getBoundingClientRect = function (this: HTMLElement) {
    const label = this.getAttribute("aria-label");
    if (planRow && label === "More games at once") return box(1600, 1000);
    if (planRow && label === "Settings") return box(1800, 1000);
    const at = rowOf(this);
    if (!at) return { left: 0, top: 0, width: 0, height: 0, right: 0, bottom: 0, x: 0, y: 0, toJSON: () => ({}) } as DOMRect;
    const wrap = stacked && at.row === "hero" && at.i >= 2;
    const column = stacked && at.row === "pick";
    const left = column ? 900 : 100 + (wrap ? at.i - 2 : at.i) * gap[at.row]!;
    const top = column ? 300 + at.i * 150 : ROW_Y[at.row]! + (wrap ? 80 : 0);
    return { left, top, width: 200, height: 60, right: left + 200, bottom: top + 60, x: left, y: top, toJSON: () => ({}) } as DOMRect;
  };
}

beforeEach(() => {
  forgetFocus();
  planRow = false;
  stacked = false;
  fakeLayout();
  window.history.replaceState({}, "", "/?tv=1");
});
afterEach(() => {
  HTMLElement.prototype.getBoundingClientRect = realRect;
  document.documentElement.removeAttribute("data-tv");
  document.documentElement.removeAttribute("data-input");
});

async function start(idle: boolean) {
  const base = fixtureApi();
  const play = vi.fn((...args: Parameters<MothApi["play"]>) => base.play(...args));
  const api: MothApi = { ...base, getArrivals: () => Promise.resolve({ prompts: [] }), getFillHours: () => Promise.resolve({ prompts: [] }), play };
  if (idle) await base.liveStop();
  const tv = renderTv(api);
  await screen.findByRole("heading", { name: "Saturday" });
  await waitFor(() => expect(document.activeElement?.getAttribute("data-focus-key")).toBeTruthy());
  return { ...tv, play };
}

const keysOf = (slot: string) => Array.from(document.querySelectorAll(`[data-focus-key^="${slot}:"]`)).map((e) => e.getAttribute("data-focus-key")!);
const focusKey = () => document.activeElement?.getAttribute("data-focus-key") ?? document.activeElement?.textContent?.trim();
const slotNow = () => document.activeElement?.getAttribute("data-focus-key")?.split(":")[0];
const focusStop = (key: string) => {
  const el = document.querySelector<HTMLElement>(`[data-focus-key="${key}"]`);
  expect(el, key).not.toBeNull();
  act(() => el!.focus());
};
const items = () => Array.from(screen.getByRole("navigation", { name: "Controller buttons" }).querySelectorAll("li")).map((li) => li.textContent);
const chipRadios = () => Array.from(document.querySelectorAll<HTMLInputElement>('[role="radiogroup"][aria-label="Time you have today"] input'));
const chipsNow = () => !!document.activeElement?.closest('[role="radiogroup"][aria-label="Time you have today"]');
const heroPart = (part: string) => keysOf("hero").find((k) => k.endsWith(`:${part}`))!;

describe("Tonight D-pad: down and up walk the rows", () => {
  it("Down from the hero's Pause lands on a pick's Play, then on a cover, then stops", async () => {
    const { press } = await start(false);
    focusStop(heroPart("pause"));
    press("down");
    expect(slotNow()).toBe("pick");
    press("down");
    expect(slotNow()).toBe("up");
    press("down");
    expect(slotNow()).toBe("up");
  });

  it("Up from a pick's Play lands on the hero's buttons, not the top bar", async () => {
    const { press } = await start(false);
    focusStop(keysOf("pick")[0]!);
    press("up");
    expect(slotNow()).toBe("hero");
  });

  it("Up from the covers visits Up next's own buttons before the picks", async () => {
    const { press } = await start(false);
    focusStop(keysOf("up")[0]!);
    press("up");
    expect(slotNow()).toBeUndefined();
    expect(document.activeElement?.closest('section[data-section="up-next"]')).not.toBeNull();
    press("up");
    expect(slotNow()).toBe("pick");
  });

  it("Down from Up next's header lands on cover 1, not cover 3", async () => {
    const { press } = await start(false);
    const covers = keysOf("up");
    expect(covers.length).toBeGreaterThan(2);
    focusStop(covers[2]!);
    press("up");
    press("right");
    press("down");
    expect(focusKey()).toBe(covers[0]);
    press("up");
    press("left");
    press("down");
    expect(focusKey()).toBe(covers[0]);
  });

  it("goes back to the column it left: Pause, down, up is Pause again", async () => {
    const { press } = await start(false);
    for (const part of ["stop", "pause", "swap", "discard"]) {
      focusStop(heroPart(part));
      press("down");
      press("up");
      expect(focusKey()).toBe(heroPart(part));
    }
  });

  it("on TV and Deck, Down walks a wrapped hero and the stacked picks before the covers, and Up walks back", async () => {
    stacked = true;
    const { press } = await start(false);
    const picks = keysOf("pick");
    expect(picks.length).toBeGreaterThan(2);
    focusStop(heroPart("pause"));
    press("down");
    expect(focusKey()).toBe(heroPart("discard"));
    press("down");
    expect(focusKey()).toBe(picks[0]);
    for (const next of picks.slice(1)) {
      press("down");
      expect(focusKey()).toBe(next);
    }
    press("down");
    expect(slotNow()).toBe("up");
    focusStop(picks.at(-1)!);
    press("up");
    expect(focusKey()).toBe(picks.at(-2));
  });

  it("the pick below is the one nearest the hero button's column", async () => {
    const { press } = await start(false);
    const picks = keysOf("pick");
    focusStop(heroPart("stop"));
    press("down");
    expect(focusKey()).toBe(picks[0]);
    focusStop(heroPart("discard"));
    press("down");
    expect(focusKey()).toBe(picks[Math.min(picks.length - 1, 1)]);
  });

  it("the pick above a cover is the one nearest its column", async () => {
    const { press } = await start(false);
    const picks = keysOf("pick");
    focusStop(keysOf("up")[0]!);
    press("up");
    press("up");
    expect(focusKey()).toBe(picks[0]);
  });

  it("Up from the hero lands on the time chips, Down from the chips comes back to the hero", async () => {
    const { press } = await start(false);
    focusStop(heroPart("pause"));
    press("up");
    expect(chipsNow()).toBe(true);
    press("down");
    expect(focusKey()).toBe(heroPart("pause"));
  });

  it("Left and Right step along the chips and stop at the ends", async () => {
    const { press } = await start(false);
    const chips = chipRadios();
    expect(chips.length).toBeGreaterThan(2);
    act(() => chips[0]!.focus());
    press("left");
    expect(document.activeElement).toBe(chips[0]);
    press("right");
    expect(document.activeElement).toBe(chips[1]);
    for (let i = 0; i < chips.length + 2; i++) press("right");
    expect(document.activeElement).toBe(chips.at(-1));
  });

  it("Up from the chips leaves the page's rows (the top bar answers)", async () => {
    const { press } = await start(false);
    act(() => chipRadios()[1]!.focus());
    press("up");
    expect(["hero", "pick", "up"]).not.toContain(slotNow());
  });

  it("Up from the chips lands on the active tab, Down from a tab lands on the chips", async () => {
    const { press } = await start(false);
    const tabs = Array.from(document.querySelectorAll<HTMLElement>(".tvbar-tabs button"));
    expect(tabs.length).toBeGreaterThan(1);
    const current = tabs.find((t) => t.getAttribute("aria-current") === "page");
    act(() => chipRadios()[1]!.focus());
    press("up");
    expect(document.activeElement).toBe(current);
    act(() => tabs.find((t) => t !== current)!.focus());
    press("down");
    expect(chipsNow()).toBe(true);
  });

  it("LT and RT still step the chips from the chips and leave focus there", async () => {
    const { press } = await start(false);
    const chips = chipRadios();
    const at = chips.findIndex((c) => c.checked);
    act(() => chips[0]!.focus());
    press("rt");
    await waitFor(() => expect(chipRadios()[at + 1]!.checked).toBe(true));
    expect(document.activeElement).toBe(chips[0]);
  });
});

describe("Tonight D-pad: left and right stay in the row", () => {
  it("walks the hero buttons, stops at the left end and crosses to the picks off the right end", async () => {
    const { press } = await start(false);
    const hero = keysOf("hero");
    focusStop(hero[0]!);
    press("left");
    expect(focusKey()).toBe(hero[0]);
    for (let i = 1; i < hero.length; i++) {
      press("right");
      expect(focusKey()).toBe(hero[i]);
    }
    press("right");
    expect(slotNow()).toBe("pick");
  });

  it("walks the covers in order", async () => {
    const { press } = await start(false);
    const keys = keysOf("up");
    focusStop(keys[0]!);
    press("right");
    expect(focusKey()).toBe(keys[1]);
    press("left");
    expect(focusKey()).toBe(keys[0]);
  });

  it("Left from a pick crosses to the hero, Right off the hero's last button crosses to a pick", async () => {
    const { press } = await start(false);
    focusStop(keysOf("pick")[0]!);
    press("left");
    expect(slotNow()).toBe("hero");
    const last = keysOf("hero").at(-1)!;
    focusStop(last);
    press("right");
    expect(slotNow()).toBe("pick");
  });

  it("an idle hero has Play and Log a session in a row", async () => {
    const { press } = await start(true);
    const hero = keysOf("hero");
    expect(hero.map((k) => k.split(":").at(-1))).toEqual(["play", "log"]);
    focusStop(hero[0]!);
    press("right");
    expect(focusKey()).toBe(hero[1]);
    press("down");
    expect(slotNow()).toBe("pick");
  });
});

describe("Tonight D-pad: the page is not left sideways", () => {
  it("Right from the Plan plus with nothing to its right stays put instead of reaching Settings", async () => {
    const { press } = await start(false);
    planRow = true;
    const plus = await screen.findByRole("button", { name: "More games at once" });
    act(() => plus.focus());
    press("right");
    expect(document.activeElement).toBe(plus);
    press("up");
    expect(document.activeElement?.getAttribute("aria-label")).not.toBe("Settings");
  });
});

describe("Tonight prompts follow focus on the pad", () => {
  it("the time buttons show on the chips, a pick and an idle hero only", async () => {
    await start(false);
    act(() => chipRadios()[1]!.focus());
    await waitFor(() => expect(items()).toContain("LTLess time"));
    focusStop(keysOf("up")[0]!);
    await waitFor(() => expect(items()).not.toContain("LTLess time"));
    const plus = await screen.findByRole("button", { name: "More games at once" });
    act(() => plus.focus());
    await waitFor(() => expect(items()).toEqual(["ASelect", "YLog missed play", "RBLibrary"]));
  });


  it("each stop shows the buttons that do something there", async () => {
    const { press, play } = await start(false);
    focusStop(heroPart("pause"));
    await waitFor(() => expect(items()).toEqual(["APause", "XRemove from queue", "YLog missed play", "RBLibrary"]));
    press("down");
    await waitFor(() => expect(items()).toEqual(["APlay", "XRemove from queue", "YLog missed play", "LTLess time", "RTMore time", "RBLibrary"]));
    press("a");
    await waitFor(() => expect(play).toHaveBeenCalledTimes(1));
    focusStop(keysOf("up")[0]!);
    await waitFor(() => expect(items()).toEqual(["APlay", "XMove or remove", "YLog missed play", "RBLibrary"]));
    focusStop(heroPart("stop"));
    await waitFor(() => expect(items()[0]).toBe("AStop and save"));
    focusStop(heroPart("swap"));
    await waitFor(() => expect(items()[0]).toBe("ANot this game?"));
    focusStop(heroPart("discard"));
    await waitFor(() => expect(items()[0]).toBe("ARemove session"));
  });

  it("A on Pause pauses and the bar then says Resume on the same button", async () => {
    const { press } = await start(false);
    focusStop(heroPart("pause"));
    await waitFor(() => expect(items()[0]).toBe("APause"));
    press("a");
    await waitFor(() => expect(items()[0]).toBe("AResume"));
  });

  it("cold start: the hero's Play and a pick's Play both say Play, Log a session says so", async () => {
    await start(true);
    await waitFor(() => expect(items()).toEqual(["APlay", "XRemove from queue", "YLog missed play", "LTLess time", "RTMore time", "RBLibrary"]));
    focusStop(heroPart("log"));
    await waitFor(() => expect(items()[0]).toBe("ALog a session"));
    focusStop(keysOf("pick")[0]!);
    await waitFor(() => expect(items()[0]).toBe("APlay"));
  });
});

describe("Tonight picks leave out the idle hero game", () => {
  it("the hero's game is not among the picks while idle", async () => {
    await start(true);
    const hero = document.querySelector<HTMLElement>("[data-focus-key^='hero:']")!.dataset.game!;
    const picks = Array.from(document.querySelectorAll<HTMLElement>("[data-focus-key^='pick:']")).map((e) => e.dataset.game);
    expect(picks.length).toBeGreaterThan(0);
    expect(picks).not.toContain(hero);
  });

  it("every other pick is still offered", async () => {
    const base = fixtureApi();
    await base.liveStop();
    const view = await base.getTonightView();
    const hero = view.now.game!.appid;
    const wanted = view.picks.slots[view.picks.chosen ?? Math.min(1, view.picks.slots.length - 1)]!.picks.map((p) => p.appid).filter((id) => id !== hero);
    await start(true);
    const shown = Array.from(document.querySelectorAll<HTMLElement>("[data-focus-key^='pick:']")).map((e) => e.dataset.game);
    expect(shown).toEqual(wanted);
  });
});
