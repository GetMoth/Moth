import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastContext } from "../../components/toast-context";
import { testApi } from "../../testApp";
import { PhoneRecording } from "./PhoneRecording";

async function mount(overrides = {}) {
  const api = testApi(overrides);
  const copy = await fixtureApi().getFirstRunCopy();
  const onDone = vi.fn();
  const toast = vi.fn();
  render(
    <ApiContext.Provider value={api}>
      <ToastContext.Provider value={toast}>
        <PhoneRecording copy={copy} onDone={onDone} />
      </ToastContext.Provider>
    </ApiContext.Provider>,
  );
  return { api, copy, onDone, toast };
}

function comeBack() {
  Object.defineProperty(document, "visibilityState", { configurable: true, value: "visible" });
  act(() => {
    document.dispatchEvent(new Event("visibilitychange"));
  });
}

describe("PhoneRecording (v24 frames 8c-8f)", () => {
  it("toasts the error when the app list cannot load", async () => {
    const { onDone, toast } = await mount({ getPhoneGames: () => Promise.reject(new Error("no list")) });
    await waitFor(() => expect(onDone).toHaveBeenCalled());
    expect(toast).toHaveBeenCalledWith(expect.stringContaining("no list"));
  });

  it("asks first, waits for the round trip, then offers the game apps ticked", async () => {
    const user = userEvent.setup();
    const setPhoneGame = vi.fn(() => fixtureApi().getPhoneGames());
    const { copy, onDone } = await mount({ setPhoneGame });
    expect(await screen.findByRole("heading", { level: 1, name: copy.hello.rec_why_title })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: copy.hello.rec_why_primary }));
    expect(await screen.findByRole("heading", { level: 1, name: copy.hello.rec_wait_title })).toBeInTheDocument();
    comeBack();
    expect(await screen.findByRole("heading", { level: 1, name: copy.hello.rec_apps_title })).toBeInTheDocument();
    expect(screen.getByRole("checkbox", { name: "Hollow Knight" })).toBeChecked();
    expect(screen.queryByRole("checkbox", { name: "Maps" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: copy.hello.rec_apps_primary_one }));
    await waitFor(() => expect(onDone).toHaveBeenCalledTimes(1));
    expect(setPhoneGame).toHaveBeenCalledWith("com.example.hollow", "local:hollow");
  });

  it("joins a game that is already in the Library instead of stopping on the error", async () => {
    const user = userEvent.setup();
    const setPhoneGame = vi.fn(() => fixtureApi().getPhoneGames());
    const lib = await fixtureApi().getLibraryView();
    const tile = lib.tiles[0]!;
    const base = await fixtureApi().getPhoneGames();
    const app = base.apps.find((a) => a.game)!;
    let asked = 0;
    const { copy, onDone } = await mount({
      openUsageSettings: () => Promise.resolve(),
      getPhoneGames: () => Promise.resolve({ ...base, usage_access: ++asked > 1, apps: [{ ...app, label: tile.name }], suggestions: [] }),
      addGame: () => Promise.reject(new Error(`${tile.name} is already in your Library.`)),
      getLibraryView: () => Promise.resolve(lib),
      setPhoneGame,
    });
    await user.click(await screen.findByRole("button", { name: copy.hello.rec_why_primary }));
    comeBack();
    await user.click(await screen.findByRole("button", { name: copy.hello.rec_apps_primary_one }));
    await waitFor(() => expect(onDone).toHaveBeenCalledTimes(1));
    expect(setPhoneGame).toHaveBeenCalledWith(app.package, tile.appid);
  });

  it("says plainly when access was not given and offers the timer instead", async () => {
    const user = userEvent.setup();
    const { copy, onDone } = await mount({ openUsageSettings: () => Promise.resolve() });
    await user.click(await screen.findByRole("button", { name: copy.hello.rec_why_primary }));
    comeBack();
    expect(await screen.findByRole("heading", { level: 1, name: copy.hello.rec_denied_title })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: copy.hello.rec_denied_primary }));
    expect(onDone).toHaveBeenCalledTimes(1);
  });

  it("Not now leaves the step without asking for anything", async () => {
    const user = userEvent.setup();
    const openUsageSettings = vi.fn(() => Promise.resolve());
    const { copy, onDone } = await mount({ openUsageSettings });
    await user.click(await screen.findByRole("button", { name: copy.hello.rec_why_secondary }));
    expect(onDone).toHaveBeenCalledTimes(1);
    expect(openUsageSettings).not.toHaveBeenCalled();
  });
});
