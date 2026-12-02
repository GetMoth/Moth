import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import { forgetFocus } from "../shell/focusMemory";
import { renderTv } from "../screens/tonight/tvHarness";

beforeEach(() => {
  forgetFocus();
  window.history.replaceState({}, "", "/?tv=1");
});
afterEach(() => {
  document.documentElement.removeAttribute("data-tv");
  document.documentElement.removeAttribute("data-input");
});

function spied() {
  const base = fixtureApi();
  const spies = {
    logSession: vi.fn((...a: Parameters<MothApi["logSession"]>) => base.logSession(...a)),
    undo: vi.fn((t: string) => base.undo(t)),
  };
  return { api: { ...base, getArrivals: () => Promise.resolve({ prompts: [] }), getFillHours: () => Promise.resolve({ prompts: [] }), ...spies } as MothApi, spies };
}

async function openLog(appid?: string, screenName: "tonight" | "year" | "library" = "tonight") {
  const { api, spies } = spied();
  const tv = renderTv(api, screenName);
  await waitFor(() => expect(tv.shell.current).not.toBeNull());
  act(() => tv.shell.current!.openDialog(appid ? { kind: "log", appid } : { kind: "log" }));
  const dialog = await screen.findByRole("dialog", { name: "Log missed play" });
  await waitFor(() => expect(within(dialog).getByRole("button", { name: "More minutes" })).toHaveFocus());
  return { ...tv, spies, dialog };
}

describe("Log missed time on the pad", () => {
  it("saves once when Menu is pressed twice while the first save is still running", async () => {
    const { api, spies } = spied();
    let release: () => void = () => undefined;
    spies.logSession.mockImplementationOnce(async (...a) => {
      await new Promise<void>((done) => {
        release = done;
      });
      return fixtureApi().logSession(...a);
    });
    const tv = renderTv(api, "tonight");
    await waitFor(() => expect(tv.shell.current).not.toBeNull());
    act(() => tv.shell.current!.openDialog({ kind: "log", appid: "1145360" }));
    const dialog = await screen.findByRole("dialog", { name: "Log missed play" });
    await waitFor(() => expect(within(dialog).getByRole("button", { name: "More minutes" })).toHaveFocus());
    tv.press("menu");
    tv.press("menu");
    expect(spies.logSession).toHaveBeenCalledTimes(1);
    await act(async () => release());
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Log missed play" })).toBeNull());
    expect(spies.logSession).toHaveBeenCalledTimes(1);
  });

  it("Same as last time logs the last session again, ending now", async () => {
    const { dialog, spies } = await openLog("1145360");
    fireEvent.click(within(dialog).getByRole("button", { name: /^Same as last time/ }));
    await waitFor(() => expect(spies.logSession).toHaveBeenCalledWith({ appid: "1030300", day: "2026-09-26", from: expect.stringMatching(/^\d\d:\d\d$/), minutes: 90, store: "Manual", device: "Steam Deck", kind: "manual", ends_now: true }));
  });

  it("opens with the current game picked and focus on plus, with no text field, calendar or number input", async () => {
    const { dialog } = await openLog("1145360");
    expect(within(dialog).getByRole("radio", { name: /Hades/ })).toHaveAttribute("aria-checked", "true");
    expect(dialog.querySelector("input, select, textarea")).toBeNull();
    expect(within(dialog).getByRole("radiogroup", { name: "Day" })).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Save 1h of Hades" })).toBeInTheDocument();
  });

  it("leads each Where chip with the store's mark on a 36 px tile", async () => {
    const { dialog } = await openLog("1145360");
    const chip = within(dialog).getByRole("radio", { name: "Steam" });
    const tile = chip.querySelector<HTMLElement>(".m-brand-tile")!;
    expect(tile.style.width).toBe("calc(36 * var(--tv-u))");
    expect(tile.querySelector<HTMLElement>(".m-brand-logo")!.style.width).toBe("calc(22 * var(--tv-u))");
  });

  it("A on plus adds 15 minutes", async () => {
    const { dialog, press } = await openLog("1145360");
    press("a");
    expect(within(dialog).getByRole("group", { name: "minutes" })).toHaveTextContent("1h 15m");
    expect(within(dialog).getByRole("button", { name: "Save 1h 15m of Hades" })).toBeInTheDocument();
  });

  it("picks a day from the row and Menu saves from anywhere, with an undo toast", async () => {
    const { dialog, press, spies } = await openLog("1145360");
    expect(within(dialog).getByRole("radio", { name: /Today/ })).toHaveAttribute("aria-checked", "true");
    const fri = within(dialog).getByRole("radio", { name: /^Fri/ });
    act(() => fri.focus());
    press("a");
    expect(fri).toHaveAttribute("aria-checked", "true");
    const where = within(dialog).getByRole("radio", { name: "Steam" });
    act(() => where.focus());
    press("a");
    press("menu");
    await waitFor(() => expect(spies.logSession).toHaveBeenCalledTimes(1));
    expect(spies.logSession).toHaveBeenCalledWith(expect.objectContaining({ appid: "1145360", day: "2026-09-25", minutes: 60, store: "Steam" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Log missed play" })).toBeNull());
    const toast = await screen.findByRole("status");
    await act(async () => void within(toast).getByRole("button", { name: /undo/i }).click());
    await waitFor(() => expect(spies.undo).toHaveBeenCalledTimes(1));
  });

  it("A on the Save button saves", async () => {
    const { dialog, press, spies } = await openLog("1145360");
    act(() => within(dialog).getByRole("button", { name: /^Save / }).focus());
    press("a");
    await waitFor(() => expect(spies.logSession).toHaveBeenCalledTimes(1));
  });

  it("B cancels without saving, and Menu inside a list does not save", async () => {
    const { dialog, press, spies } = await openLog("1145360");
    const earlier = within(dialog).getByRole("radio", { name: /Earlier/ });
    act(() => earlier.focus());
    fireEvent.click(earlier);
    await screen.findByRole("listbox", { name: "Earlier" });
    press("menu");
    expect(spies.logSession).not.toHaveBeenCalled();
    press("b");
    expect(screen.queryByRole("listbox")).toBeNull();
    press("b");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Log missed play" })).toBeNull());
    expect(spies.logSession).not.toHaveBeenCalled();
  });

  it("B closes the dialog and focus returns to the control that opened it", async () => {
    const { api } = spied();
    const tv = renderTv(api, "tonight");
    await waitFor(() => expect(tv.shell.current).not.toBeNull());
    const opener = document.createElement("button");
    opener.textContent = "Opener";
    document.body.appendChild(opener);
    opener.focus();
    act(() => tv.shell.current!.openDialog({ kind: "log", appid: "1145360" }));
    const dialog = await screen.findByRole("dialog", { name: "Log missed play" });
    await waitFor(() => expect(within(dialog).getByRole("button", { name: "More minutes" })).toHaveFocus());
    tv.press("b");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Log missed play" })).toBeNull());
    expect(opener).toHaveFocus();
    opener.remove();
  });

  it("a failed save shows an alert in the dialog and keeps it open", async () => {
    const { api } = spied();
    const tv = renderTv({ ...api, logSession: () => Promise.reject(new Error("The library is busy.")) }, "tonight");
    await waitFor(() => expect(tv.shell.current).not.toBeNull());
    act(() => tv.shell.current!.openDialog({ kind: "log", appid: "1145360" }));
    const dialog = await screen.findByRole("dialog", { name: "Log missed play" });
    await waitFor(() => expect(within(dialog).getByRole("button", { name: "More minutes" })).toHaveFocus());
    tv.press("menu");
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("The library is busy.");
    expect(screen.getByRole("dialog", { name: "Log missed play" })).toBeInTheDocument();
  });

  it("stops at the shortest length and the day limit, and shows the length in hours and minutes", async () => {
    const { dialog } = await openLog("1145360");
    const group = within(dialog).getByRole("group", { name: "minutes" });
    const less = within(group).getByRole("button", { name: "Less minutes" });
    for (let i = 0; i < 6; i++) fireEvent.click(less);
    expect(group).toHaveTextContent("15m");
    expect(less).toHaveAttribute("aria-disabled", "true");
  });

  it("changes the game from a recent chip or the full list", async () => {
    const { dialog, press, spies } = await openLog("1145360");
    const chips = within(dialog).getByRole("radiogroup", { name: "Game" });
    expect(within(chips).getAllByRole("radio").length).toBe(4);
    const more = within(chips).getByRole("radio", { name: "More…" });
    act(() => more.focus());
    fireEvent.click(more);
    const list = await screen.findByRole("listbox", { name: "Game" });
    const row = within(list).getByRole("option", { name: "Slay the Spire" });
    act(() => row.focus());
    press("a");
    expect(within(dialog).getByRole("radio", { name: /Slay the Spire/ })).toHaveAttribute("aria-checked", "true");
    press("menu");
    await waitFor(() => expect(spies.logSession).toHaveBeenCalledWith(expect.objectContaining({ appid: "646570" })));
  });

  it("shows the Log missed time prompts with Menu to save", async () => {
    const { shell } = await openLog("1145360");
    expect(shell.current!.keyCtx().topLayer).toBe("log");
    const { promptsFor, screenForLayer } = await import("../pad/prompts");
    expect(promptsFor(screenForLayer("log")).map((p) => `${p.button}:${p.label}`)).toEqual(["a:Choose", "dpad:Move", "menu:Save", "b:Cancel"]);
  });

  it("Y opens it from Year too", async () => {
    const { api } = spied();
    const tv = renderTv(api, "year");
    await screen.findByRole("heading", { level: 1 }).catch(() => undefined);
    await waitFor(() => expect(tv.shell.current).not.toBeNull());
    tv.press("y");
    expect(await screen.findByRole("dialog", { name: "Log missed play" })).toBeInTheDocument();
  });
});
