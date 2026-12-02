import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useEffect } from "react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import { ToastProvider } from "../components/Toast";
import { useShell, type DialogRequest } from "../shell/context";
import { ShellProvider } from "../shell/ShellProvider";
import { Dialogs } from "./Dialogs";

function Opener({ request }: { request: DialogRequest }) {
  const { openDialog } = useShell();
  useEffect(() => openDialog(request), [openDialog, request]);
  return null;
}

function mount(request: DialogRequest, extra: Partial<MothApi>) {
  const base = fixtureApi();
  const api: MothApi = { ...base, addGame: vi.fn(base.addGame.bind(base)), ...extra };
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider initialScreen="tonight">
          <Opener request={request} />
          <Dialogs />
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
  return api;
}

describe("search dialogs while the answer is stale", () => {
  it("Add a game: Enter before the answer arrives does not add a truncated name", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const typed = vi.fn(async (q: string) => ({ ...(await base.getAddGameView(q)), manual_name: q, blocked: null, hits: [] }));
    const api = mount({ kind: "add", query: "Tun" }, { getAddGameView: typed });
    const field = await screen.findByRole("textbox", { name: "Game name" });
    await waitFor(() => expect(screen.getByRole("button", { name: "Add to Library" })).toBeEnabled());
    await user.type(field, "ic{Enter}");
    expect(api.addGame).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Add to Library" })).toBeDisabled();
    await waitFor(() => expect(screen.getByRole("button", { name: "Add to Library" })).toBeEnabled());
    expect(typed.mock.calls.map((c) => c[0])).toEqual(["Tun", "Tunic"]);
    await user.click(screen.getByRole("button", { name: "Add to Library" }));
    expect(api.addGame).toHaveBeenCalledWith("Tunic", null, "library");
  });

  it("Same game: one lookup per pause, not per keystroke", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const lookup = vi.fn(base.getAddCopyCandidates.bind(base));
    mount({ kind: "same", appid: "1030300" }, { getAddCopyCandidates: lookup });
    await user.type(await screen.findByRole("textbox", { name: "Search your games" }), "hades");
    await waitFor(() => expect(lookup).toHaveBeenLastCalledWith("1030300", "hades"));
    expect(lookup.mock.calls.map((c) => c[1])).toEqual(["", "hades"]);
  });

  it("Unmatched: Add as new game is withheld until the picker matches the typed name", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const lookup = vi.fn(base.getUnmatchedCandidates.bind(base));
    mount({ kind: "unmatched", id: "/home/mira/Games/Heroic/Tunic" }, { getUnmatchedCandidates: lookup });
    const field = await screen.findByRole("textbox", { name: "Search your games" });
    await screen.findByRole("button", { name: "Add as new game: Tunic" });
    await user.type(field, "x");
    expect(screen.queryByRole("button", { name: /Add as new game/ })).toBeNull();
    expect(await screen.findByRole("button", { name: "Add as new game: Tunicx" })).toBeEnabled();
  });
});
