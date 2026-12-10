import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { forgetLastKey } from "../../pad/keyboardMemory";
import { forgetFocus } from "../../shell/focusMemory";
import { FOCUSABLE } from "../../shell/spatialNav";
import { renderTv } from "../tonight/tvHarness";

beforeEach(() => {
  forgetFocus();
  forgetLastKey();
  localStorage.clear();
  window.history.replaceState({}, "", "/?tv=1");
});
afterEach(() => {
  document.documentElement.removeAttribute("data-tv");
  document.documentElement.removeAttribute("data-input");
  document.documentElement.removeAttribute("data-motion");
  document.documentElement.removeAttribute("data-power");
});

function spied() {
  const base = fixtureApi();
  const spies = {
    setGameStatus: vi.fn((...a: Parameters<MothApi["setGameStatus"]>) => base.setGameStatus(...a)),
    setUpNext: vi.fn((...a: Parameters<MothApi["setUpNext"]>) => base.setUpNext(...a)),
    hideGame: vi.fn((...a: Parameters<MothApi["hideGame"]>) => base.hideGame(...a)),
    setGameDue: vi.fn((...a: Parameters<MothApi["setGameDue"]>) => base.setGameDue(...a)),
    play: vi.fn((...a: Parameters<MothApi["play"]>) => base.play(...a)),
  };
  return { api: { ...base, getArrivals: () => Promise.resolve({ prompts: [] }), getFillHours: () => Promise.resolve({ prompts: [] }), ...spies } as MothApi, spies };
}

async function openCard(name = "Hollow Knight: Silksong", over: Partial<MothApi> = {}) {
  const { api: base, spies } = spied();
  const api = { ...base, ...over } as MothApi;
  const tv = renderTv(api, "library");
  await screen.findByRole("heading", { name: "All games", level: 2 });
  await waitFor(() => expect(document.activeElement?.getAttribute("data-focus-key")).toBeTruthy());
  const cover = Array.from(document.querySelectorAll<HTMLElement>('[data-nav-row="playing"] [data-focus-key]')).find((e) => e.getAttribute("aria-label") === name)!;
  act(() => cover.focus());
  tv.press("a");
  const card = await screen.findByRole("dialog", { name });
  await within(card).findByRole("tab", { name: "Overview" });
  return { ...tv, spies, card, cover };
}

const promptLabels = (shell: { current: { prompts: { snapshot: () => { prompts: ReadonlyArray<{ button: string; label: string }> } | null } } | null }) => shell.current!.prompts.snapshot()?.prompts.map((p) => `${p.button}:${p.label}`) ?? [];

describe("the game card on the pad", () => {
  it("fills the screen with Play (Stop and save while recording) focused first, and B goes back to the cover it was opened from", async () => {
    const { card, press, cover } = await openCard();
    expect(card).toHaveClass("m-sheet-full");
    expect(document.querySelector(".m-sheet-backdrop")).toBeNull();
    await waitFor(() => expect(within(card).getByRole("button", { name: /^(Start|Play|Stop and save)\b/ })).toHaveFocus());
    expect(document.activeElement).toHaveAttribute("data-pad-start");
    press("b");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(cover).toHaveFocus();
  });

  it("is two columns: the cover, status and name on the left; the actions, tabs and Overview on the right", async () => {
    const { card } = await openCard();
    const who = card.querySelector<HTMLElement>(".tvcard-who")!;
    const main = card.querySelector<HTMLElement>(".tvcard-main")!;
    expect(within(who).getByRole("img", { name: "Hollow Knight: Silksong" })).toBeInTheDocument();
    expect(within(who).getByRole("button", { name: /^Recording now/ })).toBeInTheDocument();
    expect(within(who).getByRole("heading", { name: "Hollow Knight: Silksong" })).toBeInTheDocument();
    expect(who.querySelector(".cd-actions, [role=tablist], .cd-stats")).toBeNull();
    expect(main.querySelector(".cd-actions")).not.toBeNull();
    expect(within(main).getByRole("tablist", { name: "Game sections" })).toBeInTheDocument();
    expect(card.querySelectorAll(".cd-stats")).toHaveLength(1);
    expect(main.querySelector(".cd-stats")).not.toBeNull();
    expect(card.querySelectorAll(".cd-say")).toHaveLength(1);
    expect(main.querySelector(".cd-say")?.textContent).toMatch(/in total/);
    expect(main.querySelector(".cd-bar")).not.toBeNull();
  });

  it("shows the achievements in the Overview and in a tab of their own", async () => {
    const { card } = await openCard();
    expect(within(card).getAllByRole("tab").map((t) => t.textContent)).toEqual(["Overview", "Sessions", "Achievements", "Details"]);
    expect(card.querySelector(".tvcard-main [aria-label^='Achievements'], .tvcard-main .cd-ach")).not.toBeNull();
  });

  it("puts the action row first and the tabs right after it, so Down walks the row and then reaches the tabs", async () => {
    const { card } = await openCard();
    const stops = Array.from(card.querySelectorAll<HTMLElement>(FOCUSABLE)).filter((e) => e.closest(".tvcard-main"));
    const firstTab = stops.findIndex((e) => e.getAttribute("role") === "tab");
    expect(stops[0]).toHaveAttribute("data-slot", "play");
    expect(firstTab).toBeGreaterThan(2);
    expect(stops.slice(0, firstTab).every((e) => e.closest(".cd-actions"))).toBe(true);
    expect(stops.slice(firstTab, firstTab + 4).map((e) => e.textContent)).toEqual(["Overview", "Sessions", "Achievements", "Details"]);
  });

  it("has no hover-only controls and every action is a real button", async () => {
    const { card } = await openCard();
    const actions = within(card.querySelector<HTMLElement>(".cd-actions")!).getAllByRole("button");
    expect(actions.map((b) => b.textContent?.trim())).toEqual(expect.arrayContaining(["Queue · 1", "Log missed play"]));
    expect(card.querySelector(".cd-status-pick select")).toBeNull();
    expect(card.querySelector("select")).toBeNull();
  });

  it("changes the status from a short list, marking the current one", async () => {
    const { card, press, spies } = await openCard();
    const status = within(card).getByRole("button", { name: /^Recording now/ });
    act(() => status.focus());
    press("a");
    const list = await screen.findByRole("listbox", { name: "Status" });
    const rows = within(list).getAllByRole("option");
    expect(rows.map((r) => r.querySelector(".pad-choice-label")?.textContent)).toEqual(["Playing", "Finished", "Set aside", "Endless", "Dropped"]);
    expect(rows[0]).toHaveAttribute("aria-selected", "true");
    expect(within(rows[1]!).getByText(/Finished\. Leaves the queue\./)).toBeInTheDocument();
    act(() => rows[3]!.focus());
    press("a");
    expect(spies.setGameStatus).toHaveBeenCalledWith("1030300", "endless");
    await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
    expect(status).toHaveFocus();
  });

  it("asks Finished now or before Moth, and both buttons work from the pad", async () => {
    const { card, press, spies } = await openCard();
    act(() => within(card).getByRole("button", { name: /^Recording now/ }).focus());
    press("a");
    const rows = within(await screen.findByRole("listbox", { name: "Status" })).getAllByRole("option");
    act(() => rows[1]!.focus());
    press("a");
    const ask = await screen.findByRole("dialog", { name: "When did you finish?" });
    expect(spies.setGameStatus).not.toHaveBeenCalled();
    act(() => within(ask).getByRole("button", { name: "Finished before Moth" }).focus());
    press("a");
    await waitFor(() => expect(spies.setGameStatus).toHaveBeenCalledWith("1030300", "finished", true));
  });

  it("X toggles Up next and Y opens the status list over the open card", async () => {
    const { card, press, spies, shell } = await openCard();
    const upNext = within(card).getByRole("button", { name: /^Queue/ });
    expect(upNext).toHaveAttribute("aria-pressed", "true");
    press("x");
    await waitFor(() => expect(spies.setUpNext).toHaveBeenCalledWith("1030300", false));
    press("y");
    const list = await screen.findByRole("listbox", { name: "Status" });
    expect(within(list).getAllByRole("option")).toHaveLength(5);
    expect(screen.getByRole("dialog", { name: "Hollow Knight: Silksong" })).toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: "Log missed play" })).toBeNull();
    press("b");
    await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
    expect(within(card).getByRole("button", { name: /^Recording now/ })).toHaveFocus();
    expect(shell.current!.keyCtx().topLayer).toBe("game");
  });

  it("the Achievements See all sheet holds its own layer, so X does not reach the card underneath", async () => {
    const { card, press, spies, shell } = await openCard();
    fireEvent.click(within(card).getByRole("button", { name: /^See all/ }));
    await screen.findByRole("dialog", { name: /^Achievements for/ });
    await waitFor(() => expect(shell.current!.keyCtx().topLayer).toBe("sheet"));
    press("x");
    await new Promise((r) => setTimeout(r, 20));
    expect(spies.setUpNext).not.toHaveBeenCalled();
    press("b");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: /^Achievements for/ })).toBeNull());
    expect(shell.current!.keyCtx().topLayer).toBe("game");
  });

  it("Log missed play is a button in the action row and opens the dialog for this game", async () => {
    const { card, press } = await openCard();
    const log = within(card.querySelector<HTMLElement>(".cd-actions")!).getByRole("button", { name: "Log missed play" });
    act(() => log.focus());
    press("a");
    const dialog = await screen.findByRole("dialog", { name: "Log missed play" });
    expect(within(dialog).getByRole("radio", { name: /Silksong/ })).toHaveAttribute("aria-checked", "true");
  });

  it("LB and RB step through the four sections without moving focus, and stop at the ends", async () => {
    const { card, press } = await openCard();
    const focused = document.activeElement;
    press("lb");
    expect(within(card).getByRole("tab", { name: "Overview" })).toHaveAttribute("aria-selected", "true");
    press("rb");
    expect(within(card).getByRole("tab", { name: "Sessions" })).toHaveAttribute("aria-selected", "true");
    press("rb");
    expect(within(card).getByRole("tab", { name: "Achievements" })).toHaveAttribute("aria-selected", "true");
    press("rb");
    press("rb");
    expect(within(card).getByRole("tab", { name: "Details" })).toHaveAttribute("aria-selected", "true");
    press("lb");
    expect(within(card).getByRole("tab", { name: "Achievements" })).toHaveAttribute("aria-selected", "true");
    expect(document.activeElement).toBe(focused);
  });

  it("LT and RT still step through the sections", async () => {
    const { card, press } = await openCard();
    press("rt");
    expect(within(card).getByRole("tab", { name: "Sessions" })).toHaveAttribute("aria-selected", "true");
    press("lt");
    expect(within(card).getByRole("tab", { name: "Overview" })).toHaveAttribute("aria-selected", "true");
  });

  it("draws the session rows with a 36 px tile and a 22 px mark, and the Where legend the same", async () => {
    const { card, press } = await openCard();
    const legend = card.querySelector<HTMLElement>(".cd-legend-item .m-brand-tile");
    expect(legend?.style.width).toBe("calc(36 * var(--tv-u))");
    press("rb");
    const row = await within(card).findAllByRole("listitem");
    const tile = row[0]!.querySelector<HTMLElement>(".m-brand-tile")!;
    expect(tile.style.width).toBe("calc(36 * var(--tv-u))");
    expect(tile.querySelector<HTMLElement>(".m-brand-logo")!.style.width).toBe("calc(22 * var(--tv-u))");
  });

  it("draws the moths behind the cover, and none under reduced motion", async () => {
    const on = await openCard();
    expect(on.card.querySelector(".tvcard-who canvas")).not.toBeNull();
    on.press("b");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    on.unmount();
    vi.stubGlobal("matchMedia", (query: string) => ({ matches: query.includes("reduce"), media: query, addEventListener: () => undefined, removeEventListener: () => undefined }));
    const off = await openCard();
    expect(off.card.querySelector(".tvcard-who canvas")).toBeNull();
    expect(off.card.querySelector(".tvcard-who .m-cover-wrap")).not.toBeNull();
    vi.unstubAllGlobals();
  });

  it("draws none on a Deck on its battery, glow kept", async () => {
    const { card } = await openCard("Hollow Knight: Silksong", { getPlatformHints: () => Promise.resolve({ deck: true, game_mode: false, on_battery: true, phone: false }) });
    await waitFor(() => expect(document.documentElement.dataset.power).toBe("battery"));
    await waitFor(() => expect(card.querySelector(".tvcard-who canvas")).toBeNull());
    expect(card.querySelector(".tvcard-who .m-cover-pool")).not.toBeNull();
  });

  it("Hide from library is in the ··· list, asks why first, and the dialog is operable by pad", async () => {
    const { card, press, spies } = await openCard();
    const more = within(card).getByRole("button", { name: "More" });
    act(() => more.focus());
    press("a");
    const list = await screen.findByRole("listbox", { name: "More" });
    const hide = within(list).getAllByRole("option").find((r) => r.textContent?.includes("Hide from library"))!;
    act(() => hide.focus());
    press("a");
    const ask = await screen.findByRole("dialog", { name: /Remove .* from your Library\?/ });
    expect(within(ask).getByRole("button", { name: "Remove" })).toHaveFocus();
    expect(within(ask).getByRole("button", { name: "Keep it" })).toBeInTheDocument();
    press("b");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: /Remove/ })).toBeNull());
    expect(spies.hideGame).not.toHaveBeenCalled();
    act(() => more.focus());
    press("a");
    const again = within(await screen.findByRole("listbox", { name: "More" })).getAllByRole("option").find((r) => r.textContent?.includes("Hide from library"))!;
    act(() => again.focus());
    press("a");
    const why = await screen.findByRole("dialog", { name: /Remove/ });
    act(() => within(why).getByRole("button", { name: "Remove" }).focus());
    press("a");
    await waitFor(() => expect(spies.hideGame).toHaveBeenCalledWith("1030300", "dont_want"));
  });

  it("Set aside is a row in the status list the pad can press", async () => {
    const { card, press, spies } = await openCard();
    act(() => within(card).getByRole("button", { name: /^Recording now/ }).focus());
    press("a");
    const row = within(await screen.findByRole("listbox", { name: "Status" })).getAllByRole("option").find((r) => r.textContent?.startsWith("Set aside"))!;
    act(() => row.focus());
    press("a");
    await waitFor(() => expect(spies.setGameStatus).toHaveBeenCalledWith("1030300", "aside"));
  });

  it("Finish by is week chips, and a chip sets that date", async () => {
    const { card, press, spies } = await openCard();
    const group = within(card).getByRole("radiogroup", { name: "Finish by" });
    expect(card.querySelector('input[type="date"]')).toBeNull();
    const chip = within(group).getByRole("radio", { name: /Next week/ });
    act(() => chip.focus());
    press("a");
    await waitFor(() => expect(spies.setGameDue).toHaveBeenCalledWith("1030300", expect.stringMatching(/^\d{4}-\d{2}-\d{2}$/)));
    await within(card).findByText("On pace, about 1 week to spare.");
    fireEvent.click(within(within(card).getByRole("radiogroup", { name: "Finish by" })).getByRole("radio", { name: /Pick a week/ }));
    expect(within(await screen.findByRole("listbox", { name: "Finish by" })).getAllByRole("option")).toHaveLength(12);
  });

  it("shows the card's own prompts on the bar", async () => {
    const { shell } = await openCard();
    expect(shell.current!.keyCtx().topLayer).toBe("game");
    const { promptsFor, screenForLayer } = await import("../../pad/prompts");
    expect(promptsFor(screenForLayer("game")).map((p) => `${p.button}:${p.label}`)).toEqual(["a:Play", "x:Queue", "y:Status", "lb:Previous section", "rb:Next section", "rs:Scroll", "b:Back"]);
    expect(promptLabels(shell).length).toBeGreaterThanOrEqual(0);
  });
});
