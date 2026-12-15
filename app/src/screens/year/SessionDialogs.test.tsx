import { fireEvent, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import type { SessionItem } from "../../bindings/SessionItem";
import { ToastProvider } from "../../components/Toast";
import { mountPad } from "../../pad/padHarness";
import { SessionDialog } from "./SessionDialogs";

const ITEM = { id: "s1", appid: "not-in-list", name: "Gone Game", start: "2026-09-24T20:00", end: "2026-09-24T21:30", minutes: 90, time_label: "Thu 20:00", length_label: "1h 30m" } as unknown as SessionItem;

function open(kind: "edit" | "move", item: SessionItem = ITEM) {
  const change = vi.fn(() => Promise.resolve(true));
  mountPad(
    <ApiContext.Provider value={fixtureApi()}>
      <ToastProvider>
        <SessionDialog pending={{ kind, item }} change={change} onClose={() => {}} />
      </ToastProvider>
    </ApiContext.Provider>,
    { tv: false },
  );
  return change;
}

describe("edit session", () => {
  it("keeps Save disabled until a time changes, and ignores seconds on an unchanged value", () => {
    open("edit", { ...ITEM, start: "2026-09-24T20:00:30" } as SessionItem);
    const save = screen.getByRole("button", { name: "Save" });
    expect(save).toBeDisabled();
    fireEvent.change(screen.getByLabelText("Started"), { target: { value: "2026-09-24" } });
    expect(save).toBeDisabled();
    const [hours] = screen.getAllByRole("textbox", { name: "hours" });
    fireEvent.keyDown(hours!, { key: "7", code: "Numpad7" });
    for (const key of ["4", "5"]) fireEvent.keyDown(screen.getAllByRole("textbox", { name: "minutes" })[0]!, { key });
    expect(save).toBeEnabled();
  });
});

describe("move session", () => {
  it("shows the session's own game, finds another by typing, and picking it enables Save", async () => {
    const change = open("move");
    const box = (await screen.findByRole("combobox", { name: "Game" })) as HTMLInputElement;
    expect(box.value || box.placeholder).toBe("Gone Game");
    expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
    fireEvent.focus(box);
    fireEvent.change(box, { target: { value: "celeste" } });
    const option = await screen.findByRole("option", { name: /Celeste/ });
    fireEvent.click(option);
    const save = screen.getByRole("button", { name: "Save" });
    await waitFor(() => expect(save).toBeEnabled());
    fireEvent.click(save);
    expect(change).toHaveBeenCalledWith({ action: "move", id: "s1", appid: "504230" });
  });

  it("keeps the plain list on a TV, where the pad moves through it", async () => {
    const change = vi.fn(() => Promise.resolve(true));
    mountPad(
      <ApiContext.Provider value={fixtureApi()}>
        <ToastProvider>
          <SessionDialog pending={{ kind: "move", item: ITEM }} change={change} onClose={() => {}} />
        </ToastProvider>
      </ApiContext.Provider>,
      { tv: true },
    );
    expect(await screen.findByLabelText("Game")).toBeInTheDocument();
    expect(screen.queryByRole("combobox", { name: "Game" })).toBeNull();
  });
});
