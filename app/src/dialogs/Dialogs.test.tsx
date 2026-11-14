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

function setup(request: DialogRequest, extra: Partial<MothApi> = {}) {
  const base = fixtureApi();
  const api: MothApi = {
    ...base,
    liveSwap: vi.fn(base.liveSwap.bind(base)),
    logSession: vi.fn(base.logSession.bind(base)),
    addGame: vi.fn(base.addGame.bind(base)),
    addManualGame: vi.fn(base.addManualGame.bind(base)),
    pickGameLocation: vi.fn(base.pickGameLocation.bind(base)),
    clearGameLocation: vi.fn(base.clearGameLocation.bind(base)),
    addCopy: vi.fn(base.addCopy.bind(base)),
    ...extra,
  };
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

describe("Dialogs", () => {
  it("Swap moves the session to the picked game", async () => {
    const user = userEvent.setup();
    const api = setup({ kind: "swap" });
    await user.click(await screen.findByRole("button", { name: /Balatro/ }));
    expect(api.liveSwap).toHaveBeenCalledWith("2379780");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("Log a session sends the form with the view's defaults", async () => {
    const user = userEvent.setup();
    const api = setup({ kind: "log", appid: "1145360" });
    await screen.findByRole("dialog", { name: "Log a session" });
    await user.click(screen.getByRole("radio", { name: "2h" }));
    await user.click(screen.getByRole("button", { name: "Log it" }));
    expect(api.logSession).toHaveBeenCalledWith({ appid: "1145360", day: "2026-09-26", from: "20:14", minutes: 120, store: "Manual", device: "PC", kind: "manual", ends_now: false });
  });

  it("Same as last time logs the last session again, ending now", async () => {
    const user = userEvent.setup();
    const api = setup({ kind: "log" });
    await screen.findByRole("dialog", { name: "Log a session" });
    await user.click(screen.getByRole("button", { name: /^Save .* again/ }));
    expect(api.logSession).toHaveBeenCalledWith({ appid: "1030300", day: "2026-09-26", from: expect.stringMatching(/^\d\d:\d\d$/), minutes: 90, store: "Manual", device: "Steam Deck", kind: "manual", ends_now: true });
  });

  it("the stepper and the When chips change the form", async () => {
    const user = userEvent.setup();
    const api = setup({ kind: "log", appid: "1145360" });
    await screen.findByRole("dialog", { name: "Log a session" });
    await user.click(screen.getByRole("button", { name: "15 minutes more" }));
    await user.click(screen.getByRole("radio", { name: "Yesterday" }));
    await user.click(screen.getByRole("button", { name: "Log it" }));
    expect(api.logSession).toHaveBeenCalledWith(expect.objectContaining({ day: "2026-09-25", minutes: 75 }));
  });

  it("the Now chip logs a session that ends now, and the other chips do not", async () => {
    const user = userEvent.setup();
    const api = setup({ kind: "log", appid: "1145360" });
    await screen.findByRole("dialog", { name: "Log a session" });
    await user.click(screen.getByRole("radio", { name: "Now" }));
    await user.click(screen.getByRole("button", { name: "Log it" }));
    expect(api.logSession).toHaveBeenCalledWith(expect.objectContaining({ day: "2026-09-26", ends_now: true }));
  });

  it("the Played on chips choose the device", async () => {
    const user = userEvent.setup();
    const api = setup({ kind: "log", appid: "1145360" });
    await screen.findByRole("dialog", { name: "Log a session" });
    await user.click(screen.getByRole("radio", { name: "Switch" }));
    await user.click(screen.getByRole("button", { name: "Log it" }));
    expect(api.logSession).toHaveBeenCalledWith(expect.objectContaining({ device: "Switch" }));
  });

  it("Log a session cannot be saved under the minimum length", async () => {
    const user = userEvent.setup();
    setup({ kind: "log" });
    await screen.findByRole("dialog", { name: "Log a session" });
    const minutes = screen.getByRole("spinbutton", { name: "Minutes" });
    await user.clear(minutes);
    await user.type(minutes, "2");
    expect(screen.getByRole("button", { name: "Log it" })).toBeDisabled();
  });

  it("Add a game adds a typed name to the Library or the wishlist", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const typed = async (q: string) => ({ ...(await base.getAddGameView(q)), manual_name: q, blocked: null, hits: [] });
    const api = setup({ kind: "add", query: "Tunic" }, { getAddGameView: typed });
    await screen.findByRole("dialog", { name: "Add a game" });
    await user.click(await screen.findByRole("button", { name: "Add to Library" }));
    expect(api.addGame).toHaveBeenCalledWith("Tunic", null, "library");
  });

  it("Add a game with a chosen location adds a manual game and never shows a path", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const typed = async (q: string) => ({ ...(await base.getAddGameView(q)), manual_name: q, blocked: null, hits: [] });
    const api = setup({ kind: "add", query: "Dwarf Fortress" }, { getAddGameView: typed });
    await user.click(await screen.findByRole("button", { name: "Choose folder…" }));
    expect(api.pickGameLocation).toHaveBeenCalledWith("folder");
    expect(await screen.findByText("dwarf-fortress")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Add to Library" }));
    expect(api.addManualGame).toHaveBeenCalledWith("Dwarf Fortress", true);
    expect(api.addGame).not.toHaveBeenCalled();
  });

  it("Add a game can clear the chosen location and falls back to a plain add", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const typed = async (q: string) => ({ ...(await base.getAddGameView(q)), manual_name: q, blocked: null, hits: [] });
    const api = setup({ kind: "add", query: "Tunic" }, { getAddGameView: typed });
    await user.click(await screen.findByRole("button", { name: "Choose program…" }));
    await user.click(await screen.findByRole("button", { name: "Clear" }));
    expect(api.clearGameLocation).toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Add to Library" }));
    expect(api.addGame).toHaveBeenCalledWith("Tunic", null, "library");
  });

  it("Add a game picks a wishlist hit", async () => {
    const user = userEvent.setup();
    const api = setup({ kind: "add", query: "hades" });
    await user.click(await screen.findByRole("button", { name: /Hades II · from your wishlist/ }));
    expect(api.addGame).toHaveBeenCalledWith("Hades II", "1145350", "library");
  });

  it("Add another copy searches by name and links the picked game", async () => {
    const user = userEvent.setup();
    const api = setup({ kind: "same", appid: "1030300" });
    await screen.findByRole("dialog", { name: "Same game as…" });
    await user.type(screen.getByRole("textbox", { name: "Search your games" }), "hades");
    await user.click(await screen.findByRole("button", { name: /^Hades, Steam/ }));
    expect(api.addCopy).toHaveBeenCalledWith("1030300", "1145360");
  });

  it("two quick clicks on a game link the copy once", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    let release: () => void = () => undefined;
    const addCopy = vi.fn(async (...a: Parameters<MothApi["addCopy"]>) => {
      await new Promise<void>((done) => {
        release = done;
      });
      return base.addCopy(...a);
    });
    setup({ kind: "same", appid: "1030300" }, { addCopy });
    await screen.findByRole("dialog", { name: "Same game as…" });
    await user.type(screen.getByRole("textbox", { name: "Search your games" }), "hades");
    const hit = await screen.findByRole("button", { name: /^Hades, Steam/ });
    await user.click(hit);
    await user.click(hit);
    expect(addCopy).toHaveBeenCalledTimes(1);
    release();
  });
});
