import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import type { SessionItem } from "../bindings/SessionItem";
import { mountPad } from "../pad/padHarness";
import { renderTv } from "../screens/tonight/tvHarness";
import { SessionDialog } from "../screens/year/SessionDialogs";
import { ToastProvider } from "../components/Toast";
import { forgetFocus } from "../shell/focusMemory";

beforeEach(() => {
  forgetFocus();
  window.history.replaceState({}, "", "/?tv=1");
});
afterEach(() => {
  document.documentElement.removeAttribute("data-tv");
  document.documentElement.removeAttribute("data-input");
});

describe("Place the missing hours on the pad", () => {
  it("steps time and start with minus and plus instead of number and time fields, and Menu places the hours", async () => {
    const base = fixtureApi();
    const placeStoreHours = vi.fn((...a: Parameters<MothApi["placeStoreHours"]>) => base.placeStoreHours(...a));
    const tv = renderTv({ placeStoreHours } as Partial<MothApi>);
    await waitFor(() => expect(tv.shell.current).not.toBeNull());
    act(() => tv.shell.current!.openDialog({ kind: "place", group: "acct|2026-09-14|2026-09-24" }));
    const dialog = await screen.findByRole("dialog", { name: "Place the missing hours" });
    await waitFor(() => expect(dialog.contains(document.activeElement)).toBe(true));
    expect(dialog.querySelector('input[type="number"], input[type="time"], select')).toBeNull();
    const first = dialog.querySelector<HTMLElement>(".dg-day")!;
    const group = within(first).getAllByRole("group")[0]!;
    const before = group.querySelector("output")!.textContent;
    fireEvent.click(within(group).getByRole("button", { name: /^More time on/ }));
    expect(group.querySelector("output")!.textContent).not.toBe(before);
    const addDay = within(dialog).queryByRole("button", { name: "Add a day" });
    expect(addDay === null || addDay.getAttribute("aria-haspopup") === "listbox").toBe(true);
    await waitFor(() => expect(within(dialog).getByRole("button", { name: "Place the hours" })).toBeEnabled());
    tv.press("menu");
    await waitFor(() => expect(placeStoreHours).toHaveBeenCalledTimes(1));
  });
});

const ITEM = { id: "s1", appid: "1030300", name: "Hollow Knight: Silksong", start: "2026-09-24T20:00", end: "2026-09-24T21:30", minutes: 90, time_label: "Thu 20:00", length_label: "1h 30m" } as unknown as SessionItem;

function sessionDialog(kind: "edit" | "split", change = vi.fn(() => Promise.resolve(true))) {
  const view = mountPad(
    <ApiContext.Provider value={fixtureApi()}>
      <ToastProvider>
        <SessionDialog pending={{ kind, item: ITEM }} change={change} onClose={() => {}} />
      </ToastProvider>
    </ApiContext.Provider>,
  );
  return { ...view, change };
}

describe("session edit dialogs on the pad", () => {
  it("a second Menu while the change is still running does not send it twice", async () => {
    let finish: (ok: boolean) => void = () => undefined;
    const change = vi.fn(() => new Promise<boolean>((done) => (finish = done)));
    const { press } = sessionDialog("split", change);
    press("menu");
    press("menu");
    expect(change).toHaveBeenCalledTimes(1);
    await act(async () => finish(false));
    press("menu");
    expect(change).toHaveBeenCalledTimes(2);
  });

  it("edit uses a day and time stepper for each end, and Menu saves", async () => {
    const { change, press } = sessionDialog("edit");
    const dialog = screen.getByRole("dialog");
    expect(dialog.querySelector('input[type="datetime-local"]')).toBeNull();
    const started = within(dialog).getByRole("group", { name: "Started day" });
    expect(started).toHaveTextContent("Thu 24 Sep");
    fireEvent.click(within(started).getByRole("button", { name: "More Started day" }));
    expect(started).toHaveTextContent("Fri 25 Sep");
    const time = within(dialog).getByRole("group", { name: "Ended: time" });
    expect(time).toHaveTextContent("21:30");
    fireEvent.click(within(time).getByRole("button", { name: "Less Ended: time" }));
    expect(time).toHaveTextContent("21:15");
    press("menu");
    await waitFor(() => expect(change).toHaveBeenCalledWith({ action: "edit", id: "s1", start: "2026-09-25T20:00", end: "2026-09-24T21:15" }));
  });

  it("split uses a stepper in place of a number field", () => {
    const { change } = sessionDialog("split");
    const dialog = screen.getByRole("dialog");
    expect(dialog.querySelector('input[type="number"]')).toBeNull();
    const step = within(dialog).getByRole("group", { name: "split point" });
    expect(step).toHaveTextContent("45m");
    fireEvent.click(within(step).getByRole("button", { name: "More split point" }));
    expect(step).toHaveTextContent("50m");
    fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
    expect(change).toHaveBeenCalledWith({ action: "split", id: "s1", at_minutes: 50 });
  });
});

describe("the same dialogs on the desktop", () => {
  it("keep their native fields", () => {
    mountPad(
      <ApiContext.Provider value={fixtureApi()}>
        <ToastProvider>
          <SessionDialog pending={{ kind: "split", item: ITEM }} change={vi.fn()} onClose={() => {}} />
        </ToastProvider>
      </ApiContext.Provider>,
      { tv: false },
    );
    expect(document.querySelector('input[type="number"]')).not.toBeNull();
  });
});
