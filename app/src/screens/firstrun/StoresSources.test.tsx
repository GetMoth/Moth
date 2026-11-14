import { act, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import type { FirstRunSourceTile } from "../../bindings/FirstRunSourceTile";
import type { SyncSummary } from "../../bindings/SyncSummary";
import type { StoreConnected } from "../../bindings/StoreConnected";
import { ToastProvider } from "../../components/Toast";
import { DEFAULT_PREFS } from "../../shell/prefs";
import { renderApp, type Overrides } from "../../testApp";
import { SourceStateBlock } from "./sourceFlows";

const DUE = { display: DEFAULT_PREFS, onboarding_done: false, first_run_due: true, language: "en", rtl: false };

beforeEach(() => {
  document.documentElement.dataset.motion = "reduce";
});
afterEach(() => {
  document.documentElement.removeAttribute("data-motion");
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

async function open(scene: string, overrides: Overrides = {}) {
  vi.stubGlobal("location", { ...window.location, search: `?firstrun=${scene}` });
  const view = renderApp("tonight", overrides, DUE);
  const dialog = await screen.findByRole("dialog", { name: "Set up Moth" });
  await within(dialog).findByRole("heading", { name: /Where do you play|Anywhere else/ });
  return { ...view, dialog };
}

const store = (dialog: HTMLElement, id: string) => dialog.querySelector<HTMLElement>(`[data-store="${id}"]`)!;
const source = (dialog: HTMLElement, id: string) => dialog.querySelector<HTMLElement>(`[data-source="${id}"]`)!;

describe("Stores: the three tiles", () => {
  it("shows Steam, Epic and GOG alike, with what is read, the Experimental chip and the unofficial line before connecting", async () => {
    const { dialog } = await open("sources_idle");
    expect(within(dialog).getByText("Connect any, or none. You can add more later in Settings.")).toBeInTheDocument();
    expect(dialog.querySelectorAll(".fr-store")).toHaveLength(3);
    expect(within(store(dialog, "steam")).getByText("Your library and play time, from your public profile")).toBeInTheDocument();
    expect(within(store(dialog, "steam")).queryByText("Experimental")).not.toBeInTheDocument();
    for (const id of ["epic", "gog"]) {
      expect(within(store(dialog, id)).getByText("Experimental")).toBeInTheDocument();
      expect(within(store(dialog, id)).getByText("Unofficial. It may stop working when the service changes.")).toBeInTheDocument();
    }
    expect(within(dialog).getByText("Your library stays on this device.")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Skip for now" })).toBeEnabled();
    expect(within(dialog).getByRole("button", { name: /^Continue/ })).toBeEnabled();
    expect(within(store(dialog, "steam")).getByRole("button", { name: "Connect" })).toHaveFocus();
  });

  it("Continue and Skip for now both go on, with nothing connected", async () => {
    const user = userEvent.setup();
    const { dialog } = await open("sources_idle");
    await user.click(within(dialog).getByRole("button", { name: "Skip for now" }));
    expect(await within(dialog).findByRole("heading", { name: "Anywhere else?" })).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Back" }));
    await within(dialog).findByRole("heading", { name: "Where do you play?" });
    await user.click(within(dialog).getByRole("button", { name: /^Continue/ }));
    expect(await within(dialog).findByRole("heading", { name: "Anywhere else?" })).toBeInTheDocument();
  });

  it("there is no Steam Web API key field in first run", async () => {
    const { dialog } = await open("sources_idle");
    expect(dialog.querySelectorAll("input")).toHaveLength(0);
    expect(within(dialog).queryByText(/Web API key/i)).not.toBeInTheDocument();
  });
});

describe("Stores: Steam sign-in", () => {
  it("opens the Steam window, waits, and Cancel closes it without connecting", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open("sources_idle");
    const start = vi.spyOn(api, "steamLoginStart");
    const cancel = vi.spyOn(api, "steamLoginCancel");
    await user.click(within(store(dialog, "steam")).getByRole("button", { name: "Connect" }));
    expect(await within(dialog).findByText("Waiting for the Steam window")).toBeInTheDocument();
    expect(start).toHaveBeenCalledTimes(1);
    expect(within(dialog).getByRole("button", { name: "Use a profile name instead" })).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(within(dialog).queryByText("Waiting for the Steam window")).not.toBeInTheDocument());
    expect(cancel).toHaveBeenCalled();
    expect(within(store(dialog, "steam")).getByRole("button", { name: "Connect" })).toBeInTheDocument();
  });

  it("a signed-in answer from the window refreshes the screen to the found games", async () => {
    const user = userEvent.setup();
    let emit: (r: StoreConnected) => void = () => {};
    const { dialog, api } = await open("sources_idle", {
      onStoreConnected: (cb) => {
        emit = cb;
        return () => {};
      },
    });
    vi.spyOn(api, "getFirstRunView").mockImplementationOnce(() => fixtureApi().getFirstRunView()).mockResolvedValue(await signedIn());
    await user.click(within(store(dialog, "steam")).getByRole("button", { name: "Connect" }));
    await within(dialog).findByText("Waiting for the Steam window");
    act(() => emit({ store: "steam", ok: true, message: "Steam connected." }));
    expect(await within(dialog).findByText("Found 1,032 games")).toBeInTheDocument();
    expect(within(dialog).getByText("Signed in as Mira")).toBeInTheDocument();
  });

  it("an import starting or ending elsewhere does not close and reopen the Steam window", async () => {
    const user = userEvent.setup();
    let finishImport: (s: SyncSummary) => void = () => {};
    const privateView = async () => {
      const view = await fixtureApi().getFirstRunView();
      return { ...view, stores: { ...view.stores, tiles: view.stores.tiles.map((t) => (t.id === "steam" ? { ...t, private_games: true } : t)) } };
    };
    const { dialog, api } = await open("sources_idle", {
      getFirstRunView: privateView,
      syncStore: () => new Promise<SyncSummary>((resolve) => (finishImport = resolve)),
    });
    const start = vi.spyOn(api, "steamLoginStart");
    const cancel = vi.spyOn(api, "steamLoginCancel");
    const syncing = vi.spyOn(api, "syncStore");
    await user.click(within(store(dialog, "steam")).getByRole("button", { name: "Connect" }));
    await within(dialog).findByText("Waiting for the Steam window");
    await user.click(within(dialog).getByTestId("steam-private").querySelector("button:last-of-type")!);
    await waitFor(() => expect(syncing).toHaveBeenCalled());
    await act(async () => {
      finishImport({ toast: "Done", notes: [], failures: [] } as unknown as SyncSummary);
      await new Promise((r) => setTimeout(r, 50));
    });
    expect(start).toHaveBeenCalledTimes(1);
    expect(cancel).not.toHaveBeenCalled();
    expect(within(dialog).getByText("Waiting for the Steam window")).toBeInTheDocument();
  });

  it("the profile-name fallback has its own label, link and a way back to the window", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open("sources_idle");
    const connect = vi.spyOn(api, "steamConnectProfile");
    const link = vi.spyOn(api, "openLink");
    await user.click(within(store(dialog, "steam")).getByRole("button", { name: "Connect" }));
    await user.click(await within(dialog).findByRole("button", { name: "Use a profile name instead" }));
    const field = within(dialog).getByLabelText("Steam profile name or ID");
    const submit = within(store(dialog, "steam")).getByRole("button", { name: "Connect" });
    expect(submit).toBeDisabled();
    await user.type(field, "mira");
    await user.click(within(dialog).getByRole("button", { name: "Where do I find this?" }));
    expect(link).toHaveBeenCalledWith(expect.stringContaining("help.steampowered.com"));
    await user.click(submit);
    await waitFor(() => expect(connect).toHaveBeenCalledWith("mira"));
    expect(await within(dialog).findByText("Found 1,032 games")).toBeInTheDocument();
  });

  it("a refused profile name says why and stays on the field", async () => {
    const user = userEvent.setup();
    const { dialog } = await open("sources_idle", { steamConnectProfile: () => Promise.reject(new Error("Steam has no profile called that.")) });
    await user.click(within(store(dialog, "steam")).getByRole("button", { name: "Connect" }));
    await user.click(await within(dialog).findByRole("button", { name: "Use a profile name instead" }));
    await user.type(within(dialog).getByLabelText("Steam profile name or ID"), "nobody");
    await user.click(within(store(dialog, "steam")).getByRole("button", { name: "Connect" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("Steam has no profile called that.");
    expect(within(dialog).getByRole("button", { name: "Use the Steam window instead" })).toBeInTheDocument();
  });

  it("when the window cannot open, the tile says so and offers Pair a device", async () => {
    const user = userEvent.setup();
    const { dialog } = await open("sources_idle", { steamLoginStart: () => Promise.reject(new Error("no window")) });
    await user.click(within(store(dialog, "steam")).getByRole("button", { name: "Connect" }));
    expect(await within(dialog).findByText("This device can't open the Steam sign-in window. Sign in on another device and sync it here.")).toBeInTheDocument();
    await user.click(within(store(dialog, "steam")).getByRole("button", { name: "Pair a device" }));
    const pair = await screen.findByRole("dialog", { name: "Pair another device" });
    expect(await within(pair).findByRole("button", { name: /^Show a code on this device/ })).toBeInTheDocument();
    expect(within(pair).getByRole("button", { name: /^Enter a code from another device/ })).toBeInTheDocument();
  });
});

async function signedIn() {
  vi.stubGlobal("location", { ...window.location, search: "?firstrun=sources_connected" });
  return fixtureApi().getFirstRunView();
}

describe("Stores: other states", () => {
  it("a connected tile shows the found games and Disconnect, which toasts with no Undo and never deletes", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open("sources_connected");
    const disconnect = vi.spyOn(api, "disconnectStore");
    expect(within(store(dialog, "steam")).getByText("Found 1,032 games")).toBeInTheDocument();
    expect(within(store(dialog, "steam")).getByText("Signed in as Mira")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: /^Continue/ })).toHaveFocus();
    await user.click(within(store(dialog, "steam")).getByRole("button", { name: "Disconnect" }));
    await waitFor(() => expect(disconnect).toHaveBeenCalledWith("steam"));
    expect(await screen.findByText("Disconnected Steam. Your Steam games are hidden until you reconnect.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Undo" })).not.toBeInTheDocument();
  });

  it("a failed store keeps its calm line with Retry, and a locked keyring says so", async () => {
    const failed = await open("sources_failed");
    expect(within(store(failed.dialog, "epic")).getByText("Couldn't connect. Try again")).toBeInTheDocument();
    expect(within(store(failed.dialog, "epic")).getByRole("button", { name: "Retry" })).toBeInTheDocument();
    failed.unmount();
    const locked = await open("sources_locked");
    expect(within(store(locked.dialog, "epic")).getByText("Your system keyring is locked. Unlock it and try again.")).toBeInTheDocument();
  });

  it("an importing store shows its live count and Continue stays lit", async () => {
    const { dialog } = await open("sources_importing");
    expect(within(store(dialog, "steam")).getByText("Importing · 412 games so far")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: /^Continue/ })).toBeEnabled();
  });

  it("private game details show frame 1f with the privacy link and Try again", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open("sources_private");
    const link = vi.spyOn(api, "openLink");
    const frame = within(dialog).getByTestId("steam-private");
    expect(within(frame).getByText("Steam can't see your games yet")).toBeInTheDocument();
    await user.click(within(frame).getByRole("button", { name: "Open Steam privacy settings" }));
    expect(link).toHaveBeenCalledWith("https://steamcommunity.com/my/edit/settings?snapshot=true");
    expect(within(frame).getByRole("button", { name: "Try again" })).toBeEnabled();
  });

  it("offline: one note on top, the tiles say they need the internet, Continue still works", async () => {
    vi.spyOn(window.navigator, "onLine", "get").mockReturnValue(false);
    const { dialog } = await open("sources_idle");
    expect(within(dialog).getByRole("status")).toHaveTextContent("You're offline.");
    expect(within(dialog).queryByRole("button", { name: "Connect" })).not.toBeInTheDocument();
    expect(within(dialog).getAllByText("Needs the internet")).toHaveLength(3);
    expect(within(dialog).getByRole("button", { name: /^Continue/ })).toBeEnabled();
  });
});

describe("the state block of one source", () => {
  const tile = async (id: string): Promise<FirstRunSourceTile> => {
    vi.stubGlobal("location", { ...window.location, search: "?firstrun=sources_connected" });
    const v = await fixtureApi().getFirstRunView();
    return structuredClone(v.stores.tiles.find((t) => t.id === id)!);
  };
  const block = (t: FirstRunSourceTile, controller: boolean) =>
    render(
      <ApiContext.Provider value={fixtureApi()}>
        <ToastProvider>
          <SourceStateBlock tile={t} online controller={controller} busy={false} waiting={null} blocked={false} pairLabel="Pair a device" onConnect={() => {}} onDisconnect={() => {}} onPair={() => {}} onLine={() => {}} onWaitingCancel={() => {}} onTurnOff={() => {}} />
        </ToastProvider>
      </ApiContext.Provider>,
    );

  it("offers Disconnect with a mouse or keyboard and not on a controller", async () => {
    const t = await tile("steam");
    block(t, false);
    expect(screen.getByRole("button", { name: "Disconnect" })).toBeInTheDocument();
    cleanup();
    block(t, true);
    expect(screen.queryByRole("button", { name: "Disconnect" })).not.toBeInTheDocument();
    expect(screen.getByText("Found 1,032 games")).toBeInTheDocument();
  });
});

describe("Sources: Anywhere else?", () => {
  it("lists itch.io, Xbox, PlayStation and Nintendo with Experimental on the last two, and the pairing card last", async () => {
    const { dialog } = await open("sources_other_connected");
    expect(within(dialog).getByRole("heading", { name: "Anywhere else?" })).toBeInTheDocument();
    expect(Array.from(dialog.querySelectorAll(".fr-source")).map((r) => r.getAttribute("data-source"))).toEqual(["itch", "xbox", "playstation", "nintendo"]);
    expect(within(source(dialog, "playstation")).getByText("Experimental")).toBeInTheDocument();
    expect(within(source(dialog, "nintendo")).getByText("Experimental")).toBeInTheDocument();
    expect(within(source(dialog, "itch")).queryByText("Experimental")).not.toBeInTheDocument();
    const aside = dialog.querySelector(".fr-aside")!;
    expect(aside.lastElementChild).toBe(dialog.querySelector(".fr-pair"));
    expect(within(dialog).getByRole("button", { name: "Show a code on this device" })).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Enter a code from another device" })).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: /^Continue/ })).toBeEnabled();
    expect(within(dialog).getByRole("button", { name: "Skip for now" })).toBeInTheDocument();
  });

  it("a connected Experimental source has an on/off switch and turning it off keeps the sign-in", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open("sources_other_off");
    const off = vi.spyOn(api, "setConnectorOff");
    const sw = within(source(dialog, "playstation")).getByRole("switch", { name: "Use PlayStation" });
    expect(sw).toHaveAttribute("aria-checked", "false");
    expect(within(source(dialog, "playstation")).getByText("Refreshing paused")).toBeInTheDocument();
    await user.click(sw);
    await waitFor(() => expect(off).toHaveBeenCalledWith("playstation", false));
  });

  it("a source turned off by Moth has no switch and a Why? popover", async () => {
    const user = userEvent.setup();
    const { dialog } = await open("sources_other_moth_off");
    const row = source(dialog, "playstation");
    expect(within(row).queryByRole("switch")).not.toBeInTheDocument();
    await user.click(within(row).getByRole("button", { name: "Why?" }));
    expect(await within(row).findByText(/PlayStation changed something on its side/)).toBeInTheDocument();
  });

  it("the shared-folder suggestion: Use it syncs through the folder; Not now hides it for this first run", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open("sources_other_folder");
    const use = vi.spyOn(api, "syncUseDetectedFolder").mockResolvedValue(undefined as never);
    const card = within(dialog).getByTestId("folder-suggestion");
    expect(within(card).getByText("We found a Dropbox folder. Use it to keep devices in sync?")).toBeInTheDocument();
    await user.click(within(card).getByRole("button", { name: "Use it" }));
    await waitFor(() => expect(use).toHaveBeenCalledTimes(1));
    await user.click(within(card).getByRole("button", { name: "Not now" }));
    expect(within(dialog).queryByTestId("folder-suggestion")).not.toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Back" }));
    await user.click(await within(dialog).findByRole("button", { name: /^Continue/ }));
    await within(dialog).findByRole("heading", { name: "Anywhere else?" });
    expect(within(dialog).queryByTestId("folder-suggestion")).not.toBeInTheDocument();
  });

  it("after Use it the card says where it syncs", async () => {
    const { dialog } = await open("sources_other_folder_chosen");
    expect(within(within(dialog).getByTestId("folder-suggestion")).getByText("Syncing through ~/Dropbox/Moth")).toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: "Use it" })).not.toBeInTheDocument();
  });

  it("a nearby device is offered from the scene and Not now hides it; Pair opens pairing", async () => {
    const user = userEvent.setup();
    const { dialog } = await open("sources_other_nearby");
    const card = within(dialog).getByTestId("nearby-suggestion");
    expect(within(card).getByText("Mira's phone is on this network. Pair with it?")).toBeInTheDocument();
    await user.click(within(card).getByRole("button", { name: "Pair" }));
    await screen.findByRole("dialog", { name: "Pair another device" });
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Pair another device" })).not.toBeInTheDocument());
    await user.click(within(card).getByRole("button", { name: "Not now" }));
    expect(within(dialog).queryByTestId("nearby-suggestion")).not.toBeInTheDocument();
  });

  it("with no nearby device and no folder, no suggestion is drawn", async () => {
    const { dialog } = await open("sources_other_connected");
    expect(within(dialog).queryByTestId("nearby-suggestion")).not.toBeInTheDocument();
    expect(within(dialog).queryByTestId("folder-suggestion")).not.toBeInTheDocument();
  });

  it("the pairing buttons open the pairing flow: a code can be shown", async () => {
    const user = userEvent.setup();
    const { dialog } = await open("sources_other_connected");
    await user.click(within(dialog).getByRole("button", { name: "Show a code on this device" }));
    const pair = await screen.findByRole("dialog", { name: "Pair another device" });
    await user.click(await within(pair).findByRole("button", { name: /^Show a code on this device/ }));
    expect(await within(pair).findByTestId("pair-code")).toHaveTextContent("K7QM-2XDF");
  });

  it("offline: the sources dim and say they need the internet, pairing still works", async () => {
    vi.spyOn(window.navigator, "onLine", "get").mockReturnValue(false);
    const { dialog } = await open("sources_idle&firstrunstep=2");
    expect(within(dialog).getByRole("status")).toHaveTextContent("You're offline.");
    expect(within(dialog).getAllByText("Needs the internet").length).toBeGreaterThan(0);
    expect(within(dialog).queryByRole("button", { name: "Connect" })).not.toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Show a code on this device" })).toBeEnabled();
    expect(within(dialog).getByRole("button", { name: /^Continue/ })).toBeEnabled();
  });
});

describe("Stores: the Steam window survives other state changes", () => {
  it("a sync-scope change (new callbacks) neither cancels nor restarts the Steam window", async () => {
    const { Stores } = await import("./Stores");
    const { SyncContext } = await import("../../shell/sync");
    vi.stubGlobal("location", { ...window.location, search: "?firstrun=sources_idle" });
    const api = fixtureApi();
    const view = await api.getFirstRunView();
    const copy = await api.getFirstRunCopy();
    const start = vi.spyOn(api, "steamLoginStart");
    const cancel = vi.spyOn(api, "steamLoginCancel");
    const ui = (scope: "all" | null, onConnected: (s: string) => void) => (
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <SyncContext.Provider value={{ scope, progress: null, copy: null, start: () => {}, cancel: () => {} }}>
            <Stores copy={copy} view={view} onBack={() => {}} onNext={() => {}} onConnected={onConnected} onChanged={() => {}} />
          </SyncContext.Provider>
        </ToastProvider>
      </ApiContext.Provider>
    );
    const user = userEvent.setup();
    const { rerender, unmount } = render(ui(null, () => {}));
    await user.click(within(document.querySelector<HTMLElement>('[data-store="steam"]')!).getByRole("button", { name: "Connect" }));
    await screen.findByText("Waiting for the Steam window");
    expect(start).toHaveBeenCalledTimes(1);
    rerender(ui("all", () => {}));
    rerender(ui(null, () => {}));
    expect(start).toHaveBeenCalledTimes(1);
    expect(cancel).not.toHaveBeenCalled();
    unmount();
    expect(cancel).toHaveBeenCalledTimes(1);
  });
});
