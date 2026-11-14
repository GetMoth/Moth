import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import type { SavedRewind } from "../bindings/SavedRewind";
import { ToastProvider } from "../components/Toast";
import { ShellProvider } from "../shell/ShellProvider";
import { RewindsDialog } from "./RewindsDialog";
import { SwapDialog } from "./SwapDialog";

function mount(api: MothApi, ui: React.ReactNode) {
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider initialScreen="tonight">{ui}</ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
}

describe("double clicks in dialogs", () => {
  it("Rebuild in Your Rewinds runs once while the first is pending", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const row: SavedRewind = { scope: { kind: "month", year: 2026, month: 9 } as SavedRewind["scope"], label: "September 2026", hours_label: "12h", games: 3, action_label: "Play", saved_at: "2026-10-01" };
    let release = () => {};
    const rebuildRewind = vi.fn(
      () =>
        new Promise<Awaited<ReturnType<MothApi["rebuildRewind"]>>>((resolve) => {
          release = () => resolve({ view: undefined as never, toast: "Rebuilt", undo: "x" });
        }),
    );
    mount({ ...base, listSavedRewinds: () => Promise.resolve([row]), rebuildRewind }, <RewindsDialog onClose={() => {}} />);
    const button = await screen.findByRole("button", { name: "Rebuild" });
    await user.dblClick(button);
    expect(rebuildRewind).toHaveBeenCalledTimes(1);
    release();
    await waitFor(() => expect(rebuildRewind).toHaveBeenCalledTimes(1));
  });

  it("picking a game in Swap moves the session once", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    let release = () => {};
    const liveSwap = vi.fn(
      () =>
        new Promise<void>((resolve) => {
          release = () => resolve();
        }),
    );
    mount({ ...base, liveSwap: liveSwap as never }, <SwapDialog onClose={() => {}} />);
    await user.dblClick(await screen.findByRole("button", { name: /Balatro/ }));
    expect(liveSwap).toHaveBeenCalledTimes(1);
    release();
  });
});
