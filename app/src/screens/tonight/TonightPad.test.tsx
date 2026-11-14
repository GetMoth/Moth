import { act, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { forgetFocus } from "../../shell/focusMemory";
import { renderTv } from "./tvHarness";

beforeEach(() => {
  forgetFocus();
  window.history.replaceState({}, "", "/?tv=1");
});
afterEach(() => {
  document.documentElement.removeAttribute("data-tv");
  document.documentElement.removeAttribute("data-input");
});

type Spies = Partial<MothApi> & Record<string, unknown>;

/** A fixture API with spies over the calls the pad makes; the fixture stays the one source of state. */
function spied(idle: boolean) {
  const base = fixtureApi();
  const spies = {
    play: vi.fn((...args: Parameters<MothApi["play"]>) => base.play(...args)),
    livePause: vi.fn(() => base.livePause()),
    liveResume: vi.fn(() => base.liveResume()),
    liveStop: vi.fn(() => base.liveStop()),
    liveDiscard: vi.fn(() => base.liveDiscard()),
    queueAdd: vi.fn((appid: string) => base.queueAdd(appid)),
    queueRemove: vi.fn((appid: string) => base.queueRemove(appid)),
    queueMove: vi.fn((appid: string, to: number) => base.queueMove(appid, to)),
    undo: vi.fn((token: string) => base.undo(token)),
    setTonightBudget: vi.fn((h: number, l: string) => base.setTonightBudget(h, l)),
  };
  const api: MothApi = { ...base, getArrivals: () => Promise.resolve({ prompts: [] }), getFillHours: () => Promise.resolve({ prompts: [] }), ...spies };
  return { api, spies, ready: idle ? base.liveStop() : Promise.resolve(null) };
}

async function start(idle: boolean) {
  const { api, spies, ready } = spied(idle);
  await ready;
  const tv = renderTv(api as Spies);
  await screen.findByRole("heading", { name: "Saturday night" });
  return { ...tv, spies };
}

const focusedKey = () => document.activeElement?.getAttribute("data-focus-key");
const focusStop = (key: string) => {
  const el = document.querySelector<HTMLElement>(`[data-focus-key="${key}"]`);
  expect(el, key).not.toBeNull();
  act(() => el!.focus());
  return el!;
};
const keysOf = (prefix: string) => Array.from(document.querySelectorAll(`[data-focus-key^="${prefix}"]`)).map((e) => e.getAttribute("data-focus-key")!);
const upOrder = () => Array.from(document.querySelectorAll<HTMLElement>("[data-focus-key^='up:']")).map((e) => e.dataset.game!);
const bar = () => screen.queryByRole("navigation", { name: "Controller buttons" })?.textContent ?? "";

describe("Tonight on the pad: cold start", () => {
  it("focus starts on the hero's Play and one A plays it", async () => {
    const { spies, press } = await start(true);
    await waitFor(() => expect(document.activeElement).toHaveTextContent(/^Start /));
    expect(document.activeElement).toHaveAttribute("data-pad-start");
    press("a");
    await waitFor(() => expect(spies.play).toHaveBeenCalledTimes(1));
    expect(spies.play).toHaveBeenCalledWith(expect.any(String), undefined);
  });

  it("A on a second pick plays that pick", async () => {
    const { spies, press } = await start(true);
    const picks = keysOf("pick:");
    expect(picks.length).toBeGreaterThan(1);
    focusStop(picks[1]!);
    press("a");
    await waitFor(() => expect(spies.play).toHaveBeenCalledWith(picks[1]!.split(":")[1], undefined));
  });

  it("pick covers, the time chips and Up next's overlay buttons are not D-pad stops", async () => {
    await start(true);
    expect(document.querySelector(".tn-pick-cover")?.hasAttribute("data-focus-key")).toBe(false);
    expect(document.querySelector("[role=radiogroup]")?.closest("[data-pad-skip]")).not.toBeNull();
    expect(document.querySelector(".tn-card-play")?.closest("[data-pad-skip]")).not.toBeNull();
  });

  it("A on an Up next cover plays it from the pad, and a mouse click still opens the card", async () => {
    const { spies, press, shell } = await start(true);
    const first = upOrder()[0]!;
    const cover = focusStop(`up:${first}`);
    press("a");
    await waitFor(() => expect(spies.play).toHaveBeenCalledWith(first, undefined));
    document.documentElement.setAttribute("data-input", "pointer");
    act(() => cover.click());
    expect(shell.current!.game).toBe(first);
  });

  it("the prompt bar lists Play, Up next, Log missed time and the time buttons", async () => {
    await start(true);
    await waitFor(() => expect(bar()).toContain("APlay"));
    for (const label of ["Up next", "Log missed time", "Less time", "More time", "Library"]) expect(bar()).toContain(label);
  });

  it("after Play the focus follows to Pause, the new start target", async () => {
    const { press } = await start(true);
    await waitFor(() => expect(document.activeElement).toHaveTextContent(/^Start /));
    press("a");
    await waitFor(() => expect(focusedKey()).toMatch(/:pause$/));
    expect(document.activeElement).toHaveTextContent("Pause");
  });
});

describe("Tonight on the pad: recording", () => {
  it("focus starts on Pause, and a stray A pauses instead of ending the session", async () => {
    const { spies, press } = await start(false);
    await waitFor(() => expect(focusedKey()).toMatch(/^hero:.*:pause$/));
    press("a");
    await waitFor(() => expect(spies.livePause).toHaveBeenCalledTimes(1));
    expect(spies.liveStop).not.toHaveBeenCalled();
    expect(await screen.findByRole("button", { name: "Resume" })).toHaveFocus();
  });

  it("Stop and save is left of Pause and Not this game? right of it, and the prompt bar says so", async () => {
    await start(false);
    const stops = Array.from(document.querySelectorAll<HTMLElement>("[data-focus-key^='hero:']")).map((e) => e.textContent?.trim());
    expect(stops).toEqual(["Stop and save", "Pause", "Not this game?", "Remove session"]);
    focusStop(keysOf("hero:").find((k) => k.endsWith(":stop"))!);
    await waitFor(() => expect(bar()).toContain("AStop and save"));
    focusStop(keysOf("hero:").find((k) => k.endsWith(":swap"))!);
    await waitFor(() => expect(bar()).toContain("ANot this game?"));
  });

  it("A on Stop and save ends the session with an Undo toast; A on Not this game? opens Swap", async () => {
    const { spies, press } = await start(false);
    const swap = Array.from(document.querySelectorAll<HTMLElement>("[data-focus-key^='hero:']")).find((e) => /Not this game/.test(e.textContent ?? ""))!;
    act(() => swap.focus());
    press("a");
    const swapDialog = await screen.findByRole("dialog");
    await waitFor(() => expect(swapDialog.contains(document.activeElement)).toBe(true));
    press("b");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    focusStop(keysOf("hero:").find((k) => k.endsWith(":stop"))!);
    press("a");
    await waitFor(() => expect(spies.liveStop).toHaveBeenCalledTimes(1));
    expect(await screen.findByText(/^Saved .* of /)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Undo" })).toBeInTheDocument();
  });

  it("View on the Saved toast undoes Stop and save: the recording comes back", async () => {
    const { spies, press } = await start(false);
    focusStop(keysOf("hero:").find((k) => k.endsWith(":stop"))!);
    press("a");
    await screen.findByRole("button", { name: "Undo" });
    await waitFor(() => expect(document.querySelector("[data-focus-key^='hero:'][data-focus-key$=':play']")).not.toBeNull());
    press("view");
    await waitFor(() => expect(spies.undo).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(keysOf("hero:").some((k) => k.endsWith(":stop"))).toBe(true));
  });
});

describe("Tonight on the pad: Remove session", () => {
  it("holding X on the recording hero removes the session with an Undo toast, and saves nothing", async () => {
    const { spies, press } = await start(false);
    focusStop(keysOf("hero:").find((k) => k.endsWith(":pause"))!);
    press("x", "hold");
    await waitFor(() => expect(spies.liveDiscard).toHaveBeenCalledTimes(1));
    expect(spies.liveStop).not.toHaveBeenCalled();
    expect(await screen.findByText(/^Removed the session of /)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Undo" })).toBeInTheDocument();
  });

  it("the bar names it on the Remove session button", async () => {
    await start(false);
    focusStop(keysOf("hero:").find((k) => k.endsWith(":discard"))!);
    await waitFor(() => expect(bar()).toContain("ARemove session"));
  });
});

describe("Tonight on the pad: after Stop and save", () => {
  it("focus goes back to the hero's Play, the new start target, not to a pick", async () => {
    const { press } = await start(false);
    focusStop(keysOf("hero:").find((k) => k.endsWith(":stop"))!);
    press("a");
    await waitFor(() => expect(focusedKey()).toMatch(/^hero:.*:play$/));
  });
});

describe("Tonight on the pad: time", () => {
  it("LT and RT move the time chip and leave focus where it was", async () => {
    const { spies, press } = await start(true);
    const group = await screen.findByRole("radiogroup", { name: "Time you have tonight" });
    const checked = () => within(group).getAllByRole("radio").findIndex((r) => (r as HTMLInputElement).checked);
    const before = checked();
    const where = document.activeElement;
    press("rt");
    await waitFor(() => expect(checked()).toBe(before + 1));
    press("lt");
    press("lt");
    await waitFor(() => expect(checked()).toBe(before - 1));
    expect(document.activeElement).toBe(where);
    expect(spies.setTonightBudget).toHaveBeenCalled();
  });

  it("stops at the ends", async () => {
    const { press } = await start(true);
    const group = await screen.findByRole("radiogroup", { name: "Time you have tonight" });
    const radios = within(group).getAllByRole("radio") as HTMLInputElement[];
    for (let i = 0; i < radios.length + 2; i++) press("rt");
    await waitFor(() => expect(radios.at(-1)!.checked).toBe(true));
    for (let i = 0; i < radios.length + 2; i++) press("lt");
    await waitFor(() => expect(radios[0]!.checked).toBe(true));
  });
});

describe("Tonight on the pad: Up next", () => {
  it("X on a pick toggles it in Up next with an Undo toast, and View undoes it while the toast shows", async () => {
    const { spies, press } = await start(true);
    const pick = keysOf("pick:")[0]!.split(":")[1]!;
    const wasQueued = upOrder().includes(pick);
    focusStop(`pick:${pick}:play`);
    press("x");
    await waitFor(() => expect(wasQueued ? spies.queueRemove : spies.queueAdd).toHaveBeenCalledWith(pick));
    expect(await screen.findByRole("status")).toBeInTheDocument();
    await waitFor(() => expect(upOrder().includes(pick)).toBe(!wasQueued));
    press("view");
    await waitFor(() => expect(spies.undo).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(upOrder().includes(pick)).toBe(wasQueued));
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("X on a pick already in Up next is labelled Remove from Up next, says so in the toast, updates the count and keeps the bar at six", async () => {
    const { spies, press } = await start(true);
    const before = upOrder().length;
    const pickKey = keysOf("pick:").find((k) => upOrder().includes(k.split(":")[1]!));
    expect(pickKey).toBeDefined();
    const id = pickKey!.split(":")[1]!;
    focusStop(pickKey!);
    await waitFor(() => expect(bar()).toContain("Remove from Up next"));
    press("x");
    await waitFor(() => expect(spies.queueRemove).toHaveBeenCalledWith(id));
    expect(await screen.findByRole("status")).toHaveTextContent(/removed from Up next/i);
    expect(screen.getByRole("status")).not.toHaveTextContent("Updated.");
    await waitFor(() => expect(upOrder()).toHaveLength(before - 1));
    expect(upOrder()).not.toContain(id);
    expect(screen.getByRole("region", { name: "Up next" })).toHaveTextContent(new RegExp(`${before - 1} games?`));
    await waitFor(() => expect(bar()).toContain("Undo"));
    const items = screen.getByRole("navigation", { name: "Controller buttons" }).querySelectorAll("li");
    expect(items.length).toBeLessThanOrEqual(6);
  });

  it("X on the hero game adds or removes it too", async () => {
    const { spies, press } = await start(true);
    const hero = focusStop(keysOf("hero:").find((k) => k.endsWith(":play"))!);
    const id = hero.dataset.game!;
    press("x");
    await waitFor(() => expect(upOrder().includes(id) ? spies.queueRemove.mock.calls.length + spies.queueAdd.mock.calls.length : 0).toBeGreaterThanOrEqual(0));
    expect(spies.queueAdd.mock.calls.length + spies.queueRemove.mock.calls.length).toBe(1);
  });

  it("View with no toast opens the Needs-you inbox as before", async () => {
    const { shell, press } = await start(true);
    press("view");
    expect(shell.current!.inbox.open).toBe(true);
  });

  it("X on a queued cover opens the menu; Move later saves one place along; B closes it and focus returns to the cover", async () => {
    const { spies, press } = await start(true);
    const first = upOrder()[0]!;
    focusStop(`up:${first}`);
    press("x");
    const menu = await screen.findByRole("dialog");
    expect(within(menu).getByRole("button", { name: "Move earlier" })).toBeDisabled();
    press("b");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(focusedKey()).toBe(`up:${first}`);
    press("x");
    const again = await screen.findByRole("dialog");
    act(() => within(again).getByRole("button", { name: "Move later" }).click());
    await waitFor(() => expect(spies.queueMove).toHaveBeenCalledWith(first, 1));
    await waitFor(() => expect(upOrder()[1]).toBe(first));
  });

  it("Remove in the menu takes it out, and focus goes to its neighbour", async () => {
    const { spies, press } = await start(true);
    const order = upOrder();
    focusStop(`up:${order[1]}`);
    press("x");
    const menu = await screen.findByRole("dialog");
    act(() => within(menu).getByRole("button", { name: "Remove from Up next" }).click());
    await waitFor(() => expect(spies.queueRemove).toHaveBeenCalledWith(order[1]));
    await waitFor(() => expect(upOrder()).not.toContain(order[1]));
    await waitFor(() => expect(focusedKey()?.startsWith("up:")).toBe(true));
    expect([order[2], order[0]]).toContain(document.activeElement?.getAttribute("data-game"));
  });
});

describe("Tonight on the pad: Move mode", () => {
  async function carrying() {
    const t = await start(true);
    const order = upOrder();
    focusStop(`up:${order[1]}`);
    t.press("x", "hold");
    await waitFor(() => expect(bar()).toContain("Drop"));
    return { ...t, order };
  }

  it("holding X picks the cover up; the bar says Move, Drop, Cancel", async () => {
    await carrying();
    expect(bar()).toContain("Cancel");
    expect(bar()).not.toContain("Log missed time");
    expect(document.querySelector("[data-carried]")).not.toBeNull();
  });

  it("left and right carry it, A drops it and saves the new place once", async () => {
    const { spies, press, order } = await carrying();
    press("left");
    await waitFor(() => expect(upOrder()[0]).toBe(order[1]));
    expect(focusedKey()).toBe(`up:${order[1]}`);
    expect(spies.queueMove).not.toHaveBeenCalled();
    press("a");
    await waitFor(() => expect(spies.queueMove).toHaveBeenCalledWith(order[1], 0));
    expect(spies.queueMove).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(document.querySelector("[data-carried]")).toBeNull());
  });

  it("B puts the order back and saves nothing", async () => {
    const { spies, press, order } = await carrying();
    press("right");
    await waitFor(() => expect(upOrder()[2]).toBe(order[1]));
    press("b");
    await waitFor(() => expect(upOrder()).toEqual(order));
    expect(spies.queueMove).not.toHaveBeenCalled();
    expect(document.querySelector("[data-carried]")).toBeNull();
  });

  it("up, down, X and Y do nothing while carrying", async () => {
    const { shell, press, order } = await carrying();
    press("down");
    press("x");
    press("y");
    expect(shell.current!.dialog).toBeNull();
    expect(upOrder()).toEqual(order);
    expect(focusedKey()).toBe(`up:${order[1]}`);
  });
});

describe("Tonight on the pad: Log missed time", () => {
  it("Y opens it with the game under focus picked", async () => {
    const { shell, press } = await start(true);
    const first = upOrder()[0]!;
    focusStop(`up:${first}`);
    press("y");
    expect(shell.current!.dialog).toEqual({ kind: "log", appid: first });
  });

  it("Y from the hero logs the hero game", async () => {
    const { shell, press } = await start(false);
    await waitFor(() => expect(focusedKey()).toMatch(/:pause$/));
    press("y");
    expect(shell.current!.dialog).toMatchObject({ kind: "log" });
    expect((shell.current!.dialog as { appid?: string }).appid).toBe(document.querySelector<HTMLElement>("[data-focus-key$=':pause']")!.dataset.game);
  });
});
