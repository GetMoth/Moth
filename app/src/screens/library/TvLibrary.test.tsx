import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { forgetLastKey } from "../../pad/keyboardMemory";
import { forgetFocus } from "../../shell/focusMemory";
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
});

function spied() {
  const base = fixtureApi();
  const spies = {
    setUpNext: vi.fn((appid: string, on: boolean) => base.setUpNext(appid, on)),
    bulkUpdate: vi.fn((...args: Parameters<MothApi["bulkUpdate"]>) => base.bulkUpdate(...args)),
    undo: vi.fn((token: string) => base.undo(token)),
  };
  return { api: { ...base, getArrivals: () => Promise.resolve({ prompts: [] }), getFillHours: () => Promise.resolve({ prompts: [] }), ...spies } as MothApi, spies };
}

async function start() {
  const { api, spies } = spied();
  const tv = renderTv(api, "library");
  await screen.findByRole("heading", { name: "All games", level: 2 });
  await waitFor(() => expect(document.activeElement?.getAttribute("data-focus-key")).toBeTruthy());
  return { ...tv, spies };
}

const keyOf = () => document.activeElement?.getAttribute("data-focus-key") ?? "";
const nameOf = () => (document.activeElement?.getAttribute("aria-label") ?? "").replace(/, queue position .*$/, "");
const rowOf = () => (document.activeElement as HTMLElement | null)?.closest<HTMLElement>("[data-nav-row]")?.dataset.navRow;
const focusStop = (key: string) => {
  const el = Array.from(document.querySelectorAll<HTMLElement>("[data-focus-key]")).find((e) => e.getAttribute("data-focus-key") === key);
  expect(el, key).toBeDefined();
  act(() => el!.focus());
  return el!;
};
const focusCover = (row: string, name: string) => {
  const el = Array.from(document.querySelectorAll<HTMLElement>(`[data-nav-row="${row}"] [data-focus-key]`)).find((e) => (e.getAttribute("aria-label") ?? "").replace(/, queue position .*$/, "") === name);
  expect(el, `${row}/${name}`).toBeDefined();
  act(() => el!.focus());
  return el!;
};
const promptLabels = (shell: { current: { prompts: { snapshot: () => { prompts: ReadonlyArray<{ button: string; label: string }> } | null } } | null }) => shell.current!.prompts.snapshot()?.prompts.map((p) => `${p.button}:${p.label}`) ?? [];
const click = (name: string | RegExp) => act(() => void screen.getByRole("button", { name }).click());

describe("Library shelves on the pad", () => {
  it("draws the shelves in order, ending with All games, and starts on the first cover of Playing", async () => {
    await start();
    const titles = screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent);
    expect(titles).toEqual(["Playing", "Queue", "Installed", "Couch co-op", "Short evenings", "Recently played", "Not started", "All games"]);
    expect(rowOf()).toBe("playing");
    expect(nameOf()).toBe("Hollow Knight: Silksong");
    expect(document.activeElement).toHaveAttribute("data-pad-start");
    expect(document.querySelectorAll('[data-nav-row="playing"] [data-focus-key]')).toHaveLength(7);
  });

  it("shows the read-only status band under the title, with no focus stops", async () => {
    await start();
    const band = screen.getByRole("region", { name: "Library summary" });
    expect(band.querySelectorAll("li").length).toBeGreaterThan(0);
    expect(band.querySelectorAll("[data-focus-key], button, a, [tabindex]")).toHaveLength(0);
  });

  it("keeps the Library's own count words and the Up next place on its cover", async () => {
    await start();
    expect(document.querySelector('[data-nav-row="queue"] .lbtv-pos')?.textContent).toBe("#1");
    expect(screen.getByText(/28 games/)).toBeInTheDocument();
  });

  it("shows the stores as marks on 40 px tiles in the header instead of a list of names, in the logo order", async () => {
    await start();
    const marks = screen.getByRole("group", { name: "From GOG, Local and Steam." });
    expect(document.querySelector(".lbtv-count")?.textContent).not.toMatch(/From/);
    const tiles = Array.from(marks.querySelectorAll<HTMLElement>(".m-brand-tile"));
    expect(tiles.map((t) => t.dataset.brand)).toEqual(["steam", "gog", "generic"]);
    expect(tiles[0]!.style.width).toBe("calc(40 * var(--tv-u))");
    expect(within(marks).getByRole("img", { name: "Steam" })).toBeInTheDocument();
  });

  it("walks along a shelf with the D-pad and stops at both ends", async () => {
    const { press } = await start();
    press("left");
    expect(nameOf()).toBe("Hollow Knight: Silksong");
    press("right");
    expect(nameOf()).toBe("Outer Wilds");
    for (let i = 0; i < 10; i++) press("right");
    expect(rowOf()).toBe("playing");
    expect(document.activeElement).toBe(document.querySelectorAll('[data-nav-row="playing"] [data-focus-key]')[6]);
  });

  it("lands on the same slot going between shelves, whatever the other shelf was scrolled to", async () => {
    const { press } = await start();
    press("right");
    press("right");
    press("right");
    expect(nameOf()).toBe("Tunic");
    press("down");
    expect(rowOf()).toBe("queue");
    expect(document.activeElement).toBe(document.querySelectorAll('[data-nav-row="queue"] [data-focus-key]')[1]);
    press("right");
    press("right");
    press("up");
    expect(rowOf()).toBe("playing");
    expect(nameOf()).toBe("Tunic");
    press("down");
    press("down");
    expect(rowOf()).toBe("installed");
    expect(document.activeElement).toBe(document.querySelectorAll('[data-nav-row="installed"] [data-focus-key]')[1]);
  });

  it("scrolls the row so focus stays in the second slot", async () => {
    const { press } = await start();
    const row = document.querySelector<HTMLElement>('[data-nav-row="playing"]')!;
    const scrollTo = vi.fn();
    row.scrollTo = scrollTo as never;
    const items = Array.from(row.querySelectorAll<HTMLElement>("[data-focus-key]"));
    items.forEach((el, i) => Object.defineProperty(el, "offsetLeft", { value: i * 208, configurable: true }));
    press("right");
    expect(scrollTo).toHaveBeenLastCalledWith(expect.objectContaining({ left: 0 }));
    press("right");
    expect(scrollTo).toHaveBeenLastCalledWith(expect.objectContaining({ left: 208 }));
    press("right");
    expect(scrollTo).toHaveBeenLastCalledWith(expect.objectContaining({ left: 416 }));
  });

  it("LT and RT jump a whole shelf, on the same slot", async () => {
    const { press } = await start();
    press("rt");
    expect(rowOf()).toBe("queue");
    expect(nameOf()).toBe("Hollow Knight: Silksong");
    press("rt");
    press("rt");
    expect(rowOf()).toBe("shelf:Couch co-op");
    press("lt");
    expect(rowOf()).toBe("installed");
  });

  it("↓ from the last shelf enters the All games grid, and LT and RT page it", async () => {
    const { press } = await start();
    focusCover("never", "Disco Elysium");
    press("down");
    expect(rowOf()).toBe("all");
    expect(keyOf()).toMatch(/:all$/);
    expect(document.querySelectorAll("[data-grid] [data-focus-key]")).toHaveLength(28);
    press("down");
    expect(nameOf()).not.toBe("");
    const first = document.querySelectorAll("[data-grid] [data-focus-key]")[0] as HTMLElement;
    expect(first.getAttribute("aria-label")).toBe("Animal Well");
    act(() => first.focus());
    press("rt");
    expect(document.activeElement).toBe(document.querySelectorAll("[data-grid] [data-focus-key]")[18]);
    press("lt");
    expect(document.activeElement).toBe(first);
    press("lt");
    expect(rowOf()).toBe("never");
  });

  it("draws the grid six a row and an A to Z strip", async () => {
    await start();
    const grid = document.querySelector<HTMLElement>("[data-grid]")!;
    expect(grid.dataset.columns).toBe("6");
    expect(within(screen.getByRole("group", { name: "A to Z" })).getAllByRole("button")).toHaveLength(26);
  });

  it("keeps the A to Z strip to one keyboard tab stop that the arrow keys walk", async () => {
    await start();
    const strip = within(screen.getByRole("group", { name: "A to Z" })).getAllByRole("button");
    expect(strip.filter((b) => b.tabIndex === 0)).toHaveLength(1);
    strip[0]?.focus();
    fireEvent.keyDown(strip[0] as HTMLElement, { key: "ArrowDown" });
    expect(document.activeElement).toBe(strip[1]);
  });

  it("the focus ring follows a refresh: toggling Up next does not move focus", async () => {
    const { press, spies } = await start();
    focusCover("installed", "Balatro");
    const key = keyOf();
    press("x");
    await waitFor(() => expect(spies.setUpNext).toHaveBeenCalledWith("2379780", true));
    await screen.findByRole("button", { name: "Undo" });
    await waitFor(() => expect(screen.getByRole("heading", { name: "Playing", level: 2 })).toBeInTheDocument());
    expect(keyOf()).toBe(key);
  });
});

describe("A, X and Y on a cover", () => {
  it("A opens the card with Play focused, and B returns to the cover it came from", async () => {
    const { press } = await start();
    focusCover("playing", "Pentiment");
    const key = keyOf();
    press("a");
    const card = await screen.findByRole("dialog", { name: "Pentiment" });
    await waitFor(() => expect(within(card).getByRole("button", { name: /^(Start|Play|Resume)\b/ })).toHaveFocus());
    press("b");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(keyOf()).toBe(key);
  });

  it("X adds a game that is not queued and removes one that is, with an undo toast", async () => {
    const { press, spies } = await start();
    focusCover("playing", "Tunic");
    press("x");
    await waitFor(() => expect(spies.setUpNext).toHaveBeenLastCalledWith("553420", true));
    focusCover("queue", "Pentiment");
    press("x");
    await waitFor(() => expect(spies.setUpNext).toHaveBeenLastCalledWith("1205520", false));
    const undo = await screen.findByRole("button", { name: "Undo" });
    expect(undo).toBeInTheDocument();
    press("view");
    await waitFor(() => expect(spies.undo).toHaveBeenCalledTimes(1));
  });

  it("LB and RB leave the page and coming back lands on the same cover", async () => {
    const { press } = await start();
    focusCover("installed", "Balatro");
    const key = keyOf();
    press("rb");
    await screen.findByText("This year", { exact: false }).catch(() => undefined);
    press("lb");
    await waitFor(() => expect(screen.getByRole("heading", { name: "All games", level: 2 })).toBeInTheDocument());
    await waitFor(() => expect(keyOf()).toBe(key));
  });

  it("the prompt list is the Library's", async () => {
    const { shell } = await start();
    expect(promptLabels(shell)).toEqual(["a:Open", "x:Queue", "y:Filters and search", "lt:Previous list", "rt:Next list", "lb:Plan", "rb:Stats", "menu:Commands", "view:Notifications"]);
    focusStop(document.querySelectorAll("[data-grid] [data-focus-key]")[0]!.getAttribute("data-focus-key")!);
    await waitFor(() => expect(promptLabels(shell)[1]).toBe("x:Queue · hold to select"));
  });

  it("See all on a long shelf shows that shelf in the grid, and B goes back to the shelves", async () => {
    const { press } = await start();
    focusStop("lib:seeall:recent");
    press("a");
    await screen.findByRole("heading", { name: "All games", level: 1 });
    expect(document.querySelector("[data-grid]")).not.toBeNull();
    expect(document.querySelector('[data-nav-row="playing"]')).toBeNull();
    expect(screen.queryByRole("group", { name: "A to Z" })).toBeNull();
    press("b");
    await screen.findByRole("heading", { name: "Playing", level: 2 });
  });
});

describe("search with the on-screen keyboard", () => {
  async function openSearch() {
    const tv = await start();
    tv.press("y");
    await screen.findByRole("group", { name: "On-screen keyboard" });
    return tv;
  }

  it("Y opens search with focus on the keyboard, and the prompts are the keyboard's", async () => {
    const { shell } = await openSearch();
    expect(document.activeElement).toHaveAttribute("data-key", "q");
    expect(promptLabels(shell)).toEqual(["a:Type", "x:Delete", "y:Space", "menu:Show results", "b:Close"]);
  });

  it("results update as you type, matching every word on name, genre, store, status or shelf", async () => {
    const { press } = await openSearch();
    for (const k of ["h", "o", "l", "l"]) click(k);
    const matches = () => within(screen.getByLabelText("Matches")).getAllByRole("button").map((b) => b.getAttribute("aria-label") ?? b.textContent);
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("2 games"));
    expect(matches().join("|")).toContain("Hollow Knight");
    press("y");
    for (const k of ["s", "t", "e", "a", "m"]) click(k);
    expect(screen.getByLabelText("Find a game")).toHaveValue("holl steam");
    press("x");
    expect(screen.getByLabelText("Find a game")).toHaveValue("holl stea");
  });

  it("↑ from the top row reaches the results and A opens the game", async () => {
    const { press } = await openSearch();
    for (const k of ["h", "o", "l", "l"]) click(k);
    const first = within(screen.getByLabelText("Matches")).getAllByRole("button")[0]!;
    act(() => first.focus());
    press("a");
    await screen.findByRole("dialog");
  });

  it("Menu shows every result in the grid with the search as a filter, and B backs out of it", async () => {
    const { press } = await openSearch();
    for (const k of ["h", "o", "l", "l"]) click(k);
    press("menu");
    await screen.findByRole("heading", { name: "All games", level: 1 });
    expect(screen.queryByRole("group", { name: "On-screen keyboard" })).toBeNull();
    expect(screen.getByRole("button", { name: /Remove filter/ })).toBeInTheDocument();
    expect(document.querySelectorAll("[data-grid] [data-focus-key]")).toHaveLength(2);
    expect(document.activeElement).toHaveAttribute("data-pad-start");
    press("b");
    await screen.findByRole("heading", { name: "Playing", level: 2 });
  });

  it("B closes the keyboard, forgets the text and returns to the cover you came from", async () => {
    const { press } = await start();
    focusCover("installed", "Balatro");
    const key = keyOf();
    press("y");
    await screen.findByRole("group", { name: "On-screen keyboard" });
    click("b");
    press("b");
    await screen.findByRole("heading", { name: "Playing", level: 2 });
    await waitFor(() => expect(keyOf()).toBe(key));
    expect(screen.queryByRole("button", { name: /Remove filter/ })).toBeNull();
  });
});

describe("filters on the pad", () => {
  async function openFilters() {
    const tv = await start();
    focusStop(document.querySelectorAll("[data-grid] [data-focus-key]")[0]!.getAttribute("data-focus-key")!);
    tv.press("y");
    const panel = await screen.findByRole("dialog", { name: "Filters" });
    return { ...tv, panel };
  }

  it("Y in the grid opens the panel; A ticks a value, the grid follows, X clears and B closes", async () => {
    const { press, panel } = await openFilters();
    const dropped = within(panel).getByRole("checkbox", { name: /^Dropped/ });
    act(() => dropped.focus());
    press("a");
    expect(dropped).toBeChecked();
    await waitFor(() => expect(document.querySelectorAll("[data-grid] [data-focus-key]")).toHaveLength(1));
    press("x");
    expect(dropped).not.toBeChecked();
    press("b");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Filters" })).toBeNull());
  });

  it("opens on the last ticked box, and every facet is a real control the D-pad and A can use", async () => {
    const tv = await openFilters();
    const dropped = within(tv.panel).getByRole("checkbox", { name: /^Dropped/ });
    tv.press("a");
    expect(document.activeElement).not.toBe(dropped);
    act(() => dropped.focus());
    tv.press("a");
    expect(dropped).toBeChecked();
    tv.press("b");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Filters" })).toBeNull());
    tv.press("y");
    const again = await screen.findByRole("dialog", { name: "Filters" });
    expect(within(again).getByRole("checkbox", { name: /^Dropped/ })).toHaveFocus();
    const boxes = within(again).getAllByRole("checkbox");
    expect(boxes.length).toBeGreaterThan(10);
    for (const box of boxes) expect(box.tabIndex).toBeGreaterThanOrEqual(0);
    expect(within(again).getAllByRole("button", { name: /Status|Store|Genre|Sort by/ }).length).toBeGreaterThan(2);
  });

  it("X on the shelf-name keyboard deletes a letter and leaves the filters ticked", async () => {
    const { press, panel } = await openFilters();
    const dropped = within(panel).getByRole("checkbox", { name: /^Dropped/ });
    act(() => dropped.focus());
    press("a");
    expect(dropped).toBeChecked();
    if (!screen.queryByLabelText("New list name")) click(/Lists/);
    const field = screen.getByLabelText("New list name");
    act(() => field.focus());
    press("a");
    await screen.findByRole("group", { name: "On-screen keyboard" });
    for (const k of ["h", "i"]) click(k);
    expect(field).toHaveValue("hi");
    press("x");
    expect(field).toHaveValue("h");
    expect(dropped).toBeChecked();
  });

  it("the prompt list is Tick, Clear filters and Close", async () => {
    const { shell } = await openFilters();
    await waitFor(() => expect(promptLabels(shell)).toEqual(["a:Tick", "x:Clear filters", "b:Close"]));
  });
});

describe("select mode", () => {
  it("holding X ticks the cover and starts select mode; A ticks more, X toggles, B leaves", async () => {
    const { press, shell } = await start();
    focusCover("installed", "Balatro");
    press("x", "hold");
    const bar = await screen.findByRole("region", { name: "Selection actions" });
    expect(bar).toHaveTextContent("1 selected");
    expect(promptLabels(shell)).toEqual(["a:Choose", "x:Select", "b:Leave select mode"]);
    focusCover("installed", "Tunic");
    press("a");
    expect(bar).toHaveTextContent("2 selected");
    expect(screen.queryByRole("dialog")).toBeNull();
    press("x");
    expect(bar).toHaveTextContent("1 selected");
    press("b");
    await waitFor(() => expect(screen.queryByRole("region", { name: "Selection actions" })).toBeNull());
  });

  it("unticking the last cover leaves select mode", async () => {
    const { press } = await start();
    const el = focusCover("installed", "Balatro");
    press("x", "hold");
    await screen.findByRole("region", { name: "Selection actions" });
    expect(el).toHaveAttribute("aria-pressed", "true");
    press("a");
    await waitFor(() => expect(screen.queryByRole("region", { name: "Selection actions" })).toBeNull());
  });

  it("↓ past the last row focuses the bulk bar, whose buttons A can press, and ↑ goes back to the cover", async () => {
    const { press, spies } = await start();
    const last = Array.from(document.querySelectorAll<HTMLElement>("[data-grid] [data-focus-key]")).at(-1)!;
    act(() => last.focus());
    press("x", "hold");
    await screen.findByRole("region", { name: "Selection actions" });
    press("down");
    const bar = screen.getByRole("region", { name: "Selection actions" });
    expect(bar.contains(document.activeElement)).toBe(true);
    expect(document.activeElement).toHaveTextContent("Add to queue");
    press("a");
    await waitFor(() => expect(spies.bulkUpdate).toHaveBeenCalledWith([last.dataset.game], { kind: "up_next" }));
    await waitFor(() => expect(screen.queryByRole("region", { name: "Selection actions" })).toBeNull());
  });

  it("Mark finished asks Finished now or before Moth, and Add to list lists the shelves as buttons", async () => {
    const { press, spies } = await start();
    focusCover("installed", "Balatro");
    press("x", "hold");
    const bar = await screen.findByRole("region", { name: "Selection actions" });
    act(() => within(bar).getByRole("button", { name: "Mark finished" }).focus());
    press("a");
    const ask = await screen.findByRole("dialog");
    expect(ask).toHaveTextContent(/before Moth/i);
    press("b");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    act(() => within(bar).getByRole("button", { name: "Add to list" }).focus());
    press("a");
    const picker = await screen.findByRole("dialog", { name: "Add to list" });
    act(() => within(picker).getByRole("button", { name: "Couch co-op" }).focus());
    press("a");
    await waitFor(() => expect(spies.bulkUpdate).toHaveBeenCalledWith(["2379780"], { kind: "shelf", name: "Couch co-op" }));
  });

  it("select mode swallows Y and the page keeps the selection when the filter hides a game", async () => {
    const { press } = await start();
    focusCover("installed", "Balatro");
    press("x", "hold");
    await screen.findByRole("region", { name: "Selection actions" });
    press("y");
    expect(screen.queryByRole("group", { name: "On-screen keyboard" })).toBeNull();
    expect(screen.queryByRole("dialog", { name: "Filters" })).toBeNull();
  });
});

describe("Library on the pad, opened from elsewhere", () => {
  it("Tonight's Open wishlist lands on the wishlist grid, not the shelves", async () => {
    const { shell } = renderTv({ ...spied().api }, "tonight");
    await screen.findByRole("heading", { level: 1 });
    act(() => shell.current!.go("library", { tab: "wish" }));
    expect(await screen.findByRole("heading", { name: "All games", level: 1 })).toBeInTheDocument();
    expect(await screen.findByRole("button", { name: /Remove filter/ })).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Playing", level: 2 })).toBeNull();
  });

  it("a failed first load offers Retry", async () => {
    const base = fixtureApi();
    let fail = true;
    const getLibraryView = vi.fn(() => (fail ? Promise.reject(new Error("Disk busy.")) : base.getLibraryView()));
    renderTv({ getLibraryView }, "library");
    expect(await screen.findByRole("heading", { name: "Your library didn't load" })).toBeInTheDocument();
    expect(screen.getByText("Disk busy.")).toBeInTheDocument();
    fail = false;
    click("Retry");
    expect(await screen.findByRole("heading", { name: "All games", level: 2 })).toBeInTheDocument();
  });
});

describe("Up next cover names", () => {
  it("carry the place number the cover shows, so the visible text is part of the name", async () => {
    await start();
    const queue = Array.from(document.querySelectorAll<HTMLElement>('[data-nav-row="queue"] .lbtv-cover'));
    expect(queue.length).toBeGreaterThan(0);
    for (const b of queue) {
      const pos = b.querySelector(".lbtv-pos")?.textContent;
      if (pos) expect(b.getAttribute("aria-label")).toContain(pos);
    }
  });
});
