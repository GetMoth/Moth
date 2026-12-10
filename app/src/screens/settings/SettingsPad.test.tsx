import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { forgetFocus } from "../../shell/focusMemory";
import { renderTv } from "../tonight/tvHarness";
import { forgetSettingsGroup } from "./target";
import { steamExpanded } from "./steamExpanded.testkit";

beforeEach(() => {
  forgetFocus();
  forgetSettingsGroup();
  window.history.replaceState({}, "", "/?tv=1");
});
afterEach(() => {
  document.documentElement.removeAttribute("data-tv");
  document.documentElement.removeAttribute("data-input");
  forgetSettingsGroup();
});

const focusedKey = () => document.activeElement?.getAttribute("data-focus-key");
const nav = () => screen.getByRole("navigation", { name: "Settings groups" });
const active = () => within(nav()).getByRole("button", { current: "page" }).textContent;
const onGroup = (name: RegExp) => waitFor(() => expect(active()).toMatch(name));
const bar = () => screen.queryByRole("navigation", { name: "Controller buttons" })?.textContent ?? "";

async function start(overrides: Parameters<typeof renderTv>[0] = {}) {
  const tv = renderTv(overrides, "settings");
  await screen.findByRole("heading", { name: "Stores" });
  await waitFor(() => expect(focusedKey()).toBe("st:nav:stores"));
  return tv;
}

describe("Settings on the pad: groups and rows", () => {
  it("focus starts on the open group in the list, and the prompt bar offers the list's buttons", async () => {
    await start();
    expect(document.activeElement).toHaveAttribute("data-pad-start");
    await waitFor(() => expect(bar()).toContain("Enter"));
    expect(bar()).toContain("Group");
    expect(bar()).not.toContain("Change");
  });

  it("up and down choose a group and its rows show as the group gets focus", async () => {
    const tv = await start();
    tv.press("down");
    await onGroup(/^Recording/);
    await screen.findAllByRole("heading", { name: "Recording" });
    expect(focusedKey()).toBe("st:nav:tracking");
    tv.press("down");
    await onGroup(/^Look/);
    tv.press("up");
    tv.press("up");
    await onGroup(/^Stores/);
    await screen.findByRole("heading", { name: "Stores" });
  });

  it("right enters the group's rows, B steps back to the list and B again leaves Settings", async () => {
    const tv = await start();
    tv.press("down");
    await onGroup(/^Recording/);
    tv.press("right");
    await waitFor(() => expect(focusedKey()).toMatch(/^st:tracking:/));
    await waitFor(() => expect(bar()).toContain("Back"));
    expect(bar()).toContain("Change");
    tv.press("b");
    expect(focusedKey()).toBe("st:nav:tracking");
    tv.press("b");
    await waitFor(() => expect(tv.shell.current!.screen).toBe("tonight"));
  });

  it("each group remembers its row: coming back to it lands on the row you left", async () => {
    const tv = await start();
    tv.press("down");
    await onGroup(/^Recording/);
    tv.press("right");
    await waitFor(() => expect(focusedKey()).toMatch(/^st:tracking:/));
    const rows = Array.from(document.querySelectorAll<HTMLElement>(".st-group [data-focus-key]"));
    act(() => rows[2]!.focus());
    const row = focusedKey();
    expect(row).toMatch(/^st:tracking:/);
    tv.press("b");
    tv.press("down");
    await onGroup(/^Look/);
    tv.press("up");
    await onGroup(/^Recording/);
    tv.press("right");
    expect(focusedKey()).toBe(row);
  });

  it("A flips a switch", async () => {
    const tv = await start();
    tv.press("down");
    await onGroup(/^Recording/);
    tv.press("right");
    const first = document.activeElement as HTMLElement;
    expect(first).toHaveAttribute("role", "switch");
    const before = first.getAttribute("aria-checked");
    tv.press("a");
    await waitFor(() => expect(document.querySelector(`[data-focus-key="${first.getAttribute("data-focus-key")}"]`)?.getAttribute("aria-checked")).not.toBe(before));
  });

  it("every choice is a button that opens a list: A opens it, A picks, B closes, and focus returns", async () => {
    const tv = await start();
    for (let i = 0; i < 2; i++) tv.press("down");
    await onGroup(/^Look/);
    expect(document.querySelector(".seg")).toBeNull();
    const choice = screen.getByRole("button", { name: "Button prompts" });
    expect(choice).toHaveAttribute("aria-haspopup", "listbox");
    act(() => choice.focus());
    tv.press("a");
    const list = await screen.findByRole("listbox", { name: "Button prompts" });
    expect(within(list).getAllByRole("option").length).toBeGreaterThan(2);
    tv.press("b");
    await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
    expect(document.activeElement).toBe(choice);
    tv.press("a");
    const again = await screen.findByRole("listbox", { name: "Button prompts" });
    act(() => within(again).getByRole("option", { name: /PlayStation/ }).focus());
    tv.press("a");
    await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
    await waitFor(() => expect(screen.getByRole("button", { name: "Button prompts" })).toHaveTextContent(/PlayStation/));
  });

  it("a store that needs a browser sign-in says to connect on a computer and has no Connect button, QR or link", async () => {
    await start(steamExpanded());
    const epic = screen.getByText("Epic", { selector: ".st-row-label" }).closest(".st-store") as HTMLElement;
    expect(within(epic).getByText("Connect stores on your computer")).toBeInTheDocument();
    expect(within(epic).queryByRole("button", { name: "Connect" })).toBeNull();
    expect(within(epic).getByRole("button", { name: "Finish on your computer" })).toBeInTheDocument();
    expect(epic.querySelector("canvas, svg[role='img'], a[href]")).toBeNull();
    const steam = screen.getByText("Steam", { selector: ".st-row-label" }).closest(".st-store") as HTMLElement;
    expect(within(steam).queryByText("Connect stores on your computer")).toBeNull();
    const xbox = screen.getByText("Xbox", { selector: ".st-row-label" }).closest(".st-store") as HTMLElement;
    expect(within(xbox).getByRole("button", { name: "Connect" })).toBeInTheDocument();
  });

  it("Finish on your computer opens the sign-in screen with the store's 84 px mark, and Done checks and closes it", async () => {
    await start();
    const epic = screen.getByText("Epic", { selector: ".st-row-label" }).closest(".st-store") as HTMLElement;
    fireEvent.click(within(epic).getByRole("button", { name: "Finish on your computer" }));
    const dialog = await screen.findByRole("dialog", { name: "Finish connecting Epic on your computer" });
    const tile = dialog.querySelector<HTMLElement>(".m-brand-tile")!;
    expect(tile.style.width).toBe("calc(84 * var(--tv-u))");
    expect(tile.dataset.brand).toBe("epic");
    expect(dialog.querySelector("canvas, a[href]")).toBeNull();
    fireEvent.click(within(dialog).getByRole("button", { name: "Done" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("the delete-everything confirmation is typed on the on-screen keyboard", async () => {
    const tv = await start();
    for (let i = 0; i < 5; i++) tv.press("down");
    await onGroup(/^Privacy & data/);
    fireEvent.click(await screen.findByRole("button", { name: /^What Moth keeps/ }));
    await screen.findByRole("button", { name: /Delete/ });
    const open = screen.getByRole("button", { name: /Delete/ });
    act(() => open.focus());
    expect(document.activeElement).toBe(open);
    tv.press("a");
    const dialog = await screen.findByRole("alertdialog");
    const field = within(dialog).getByRole("textbox");
    expect(field).toHaveAttribute("inputmode", "none");
    act(() => field.focus());
    tv.press("a");
    const keyboard = await screen.findByRole("group", { name: "On-screen keyboard" });
    const key = (id: string) => keyboard.querySelector<HTMLElement>(`[data-key="${id}"]`)!;
    for (const ch of "DELETE") {
      act(() => key(ch.toLowerCase()).focus());
      tv.press("a");
    }
    await waitFor(() => expect((field as HTMLInputElement).value.toLowerCase()).toBe("delete"));
  });

  it("the last group is the Controller map, listing every button and the four sets", async () => {
    await start();
    const last = within(nav()).getAllByRole("button").filter((b) => b.hasAttribute("data-group")).at(-1)!;
    expect(last).toHaveAttribute("data-group", "controller");
    fireEvent.click(last);
    await screen.findByRole("heading", { name: "The prompt bar on Plan", level: 2 });
    for (const what of [/^Move focus/, /^Select\./, /^Back one step/, /^Add to or remove/, /^Filters and search/, /^Command list/, /^Notifications\. Undo/]) expect(screen.getByText(what)).toBeInTheDocument();
    for (const name of ["Xbox", "PlayStation", "Steam Deck", "Nintendo Switch"]) expect(screen.getByText(name)).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "From the desktop layout", level: 2 })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Focus", level: 2 })).toBeInTheDocument();
    const pane = document.querySelector(".st-pad-cols")!;
    expect(pane.querySelectorAll("button, a, input, [tabindex], [data-focus-key]")).toHaveLength(0);
  });
});
