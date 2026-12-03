import { act, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import type { FirstRunSourceTile } from "../../bindings/FirstRunSourceTile";
import type { SyncSummary } from "../../bindings/SyncSummary";
import type { StoreConnected } from "../../bindings/StoreConnected";
import type { SteamQrView } from "../../bindings/SteamQrView";
import qrWaiting from "../../api/fixtures/first_run/steam_qr_waiting.json";
import qrDone from "../../api/fixtures/first_run/steam_qr_done.json";
import steamIdle from "../../api/fixtures/settings/steam-setup-idle.json";
import type { SteamSetup } from "../../bindings/SteamSetup";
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
  await within(dialog).findByRole("heading", { name: "Where do you play?" });
  return { ...view, dialog };
}

const store = (dialog: HTMLElement, id: string) => dialog.querySelector<HTMLElement>(`[data-store="${id}"]`)!;

describe("Stores: the first tiles", () => {
  it("shows Steam, Epic and GOG alike, with what is read, the Experimental chip and the unofficial line before connecting", async () => {
    const { dialog } = await open("sources_idle");
    expect(within(dialog).getByText("Connect any, or none. You can add more later in Settings.")).toBeInTheDocument();
    expect(dialog.querySelectorAll(".fr-store")).toHaveLength(8);
    expect(Array.from(dialog.querySelectorAll(".fr-store")).map((r) => r.getAttribute("data-store"))).toEqual(["steam", "epic", "gog", "itch", "xbox", "playstation", "nintendo", "pair"]);
    expect(within(store(dialog, "steam")).getByText("Your library, and play time where your public profile shows it")).toBeInTheDocument();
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
    expect(await within(dialog).findByRole("heading", { name: "Hours a week" })).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Back" }));
    await within(dialog).findByRole("heading", { name: "Where do you play?" });
    await user.click(within(dialog).getByRole("button", { name: /^Continue/ }));
    expect(await within(dialog).findByRole("heading", { name: "Hours a week" })).toBeInTheDocument();
  });

  it("no key field sits in the tiles: the key is asked for in its dialog, after Connect", async () => {
    const { dialog } = await open("sources_idle");
    expect(dialog.querySelectorAll("input")).toHaveLength(0);
    expect(within(dialog).queryByLabelText(/Web API key/i)).not.toBeInTheDocument();
  });
});

const WARNING = "Moth doesn't sign in to your Steam account. Steam's security can treat third-party sign-ins as a stolen session.";
const GUARD_LINE = "Steam only gives a key to accounts with Steam Guard on the phone. If it blocks you, use your profile name instead.";
/** The key dialog as Rust gives it while Steam is not connected (the dev fixture's Settings has Steam connected). */
const noKey: Overrides = { getSteamSetup: () => Promise.resolve(steamIdle as SteamSetup) };

/** First run as Rust gives it with the Steam window on (`STEAM_WINDOW_SHIPPED`): `steam_fallback.window`. */
const withWindow = (): Overrides => ({
  getFirstRunView: () => fixtureApi().getFirstRunView().then((v) => ({ ...v, stores: { ...v.stores, steam_fallback: { ...v.stores.steam_fallback, window: true } } })),
});

/** First run as Rust gives it with the QR sign-in and the Steam window on: `steam_fallback.qr` and `window`, no warning. */
const withQr = (): Overrides => ({
  getFirstRunView: () => fixtureApi().getFirstRunView().then((v) => ({ ...v, stores: { ...v.stores, steam_fallback: { ...v.stores.steam_fallback, qr: true, window: true, warning: null } } })),
});

describe("Stores: Steam connects with a profile name or the key", () => {
  it("Connect opens one dialog with the two ways, the profile name chosen; no window, no QR code, no sign-in", async () => {
    const user = userEvent.setup();
    const qrStart = vi.fn(() => Promise.resolve(qrWaiting as SteamQrView));
    const { dialog, api } = await open("sources_idle", { ...noKey, steamQrStart: qrStart });
    const start = vi.spyOn(api, "steamLoginStart");
    expect(within(store(dialog, "steam")).getByText(WARNING)).toBeInTheDocument();
    await user.click(within(store(dialog, "steam")).getByRole("button", { name: "Connect" }));
    const profile = await screen.findByRole("dialog", { name: "Connect Steam" });
    const ways = within(profile).getByRole("radiogroup", { name: "How Moth finds your Steam games" });
    expect(within(ways).getByRole("radio", { name: /Profile name.*Easiest/ })).toHaveAttribute("aria-checked", "true");
    expect(within(ways).getByRole("radio", { name: /Steam key/ })).toHaveAttribute("aria-checked", "false");
    expect(within(profile).getByLabelText("Steam profile name or ID")).toBeInTheDocument();
    expect(within(profile).queryByRole("button", { name: "Use a key instead" })).toBeNull();
    expect(within(profile).getByRole("button", { name: "Where do I find this?" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Steam window/ })).toBeNull();
    expect(screen.queryByText(/Steam app/)).toBeNull();
    expect(start).not.toHaveBeenCalled();
    expect(qrStart).not.toHaveBeenCalled();
  });

  it("a profile name connects Steam with no key, and the tile shows the found games", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open("sources_idle", noKey);
    const byName = vi.spyOn(api, "steamConnectProfile");
    const save = vi.spyOn(api, "setSteamCredentials");
    await user.click(within(store(dialog, "steam")).getByRole("button", { name: "Connect" }));
    const profile = await screen.findByRole("dialog", { name: "Connect Steam" });
    await user.type(within(profile).getByLabelText("Steam profile name or ID"), "some-profile");
    await user.click(within(profile).getByRole("button", { name: "Connect" }));
    await waitFor(() => expect(byName).toHaveBeenCalledWith("some-profile"));
    expect(save).not.toHaveBeenCalled();
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Connect Steam" })).toBeNull());
  });

  it("the Steam key choice shows the Steam Guard callout, four steps with the key page to copy, and the profile name back", async () => {
    const user = userEvent.setup();
    const { dialog } = await open("sources_idle", noKey);
    await user.click(within(store(dialog, "steam")).getByRole("button", { name: "Connect" }));
    const keys = await screen.findByRole("dialog", { name: "Connect Steam" });
    await user.click(within(keys).getByRole("radio", { name: /Steam key/ }));
    expect(within(keys).getByRole("radio", { name: /Steam key/ })).toHaveAttribute("aria-checked", "true");
    expect(within(keys).getByText(WARNING)).toBeInTheDocument();
    expect(within(keys).getByTestId("steam-guard")).toHaveTextContent(GUARD_LINE);
    const guide = within(keys).getByTestId("steam-key-guide");
    expect(guide.querySelectorAll(":scope > li")).toHaveLength(4);
    expect(within(guide).getByLabelText("Steam Web API key page")).toHaveValue("https://steamcommunity.com/dev/apikey");
    expect(within(keys).getByRole("button", { name: "Connect Steam" })).toBeInTheDocument();
    await user.click(within(keys).getByRole("radio", { name: /Profile name/ }));
    expect(await screen.findByLabelText("Steam profile name or ID")).toBeInTheDocument();
    expect(within(keys).queryByLabelText("Web API key")).toBeNull();
  });

  it("saving the key closes the dialog and the tile shows the found games", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open("sources_idle", noKey);
    const save = vi.spyOn(api, "setSteamCredentials");
    await user.click(within(store(dialog, "steam")).getByRole("button", { name: "Connect" }));
    await user.click(await screen.findByRole("radio", { name: /Steam key/ }));
    const keys = await screen.findByRole("dialog", { name: "Connect Steam" });
    await user.type(within(keys).getByLabelText("Web API key"), "0123456789ABCDEF0123456789ABCDEF");
    await user.type(within(keys).getByLabelText("SteamID (the 17-digit number)"), "76561198000000000");
    await user.click(within(keys).getByRole("button", { name: "Connect Steam" }));
    await waitFor(() => expect(save).toHaveBeenCalledWith("0123456789ABCDEF0123456789ABCDEF", "76561198000000000"));
    expect(await within(dialog).findByText("Found 1,032 games")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Connect Steam" })).toBeNull());
  });

  it("closing the Steam dialog leaves Steam not connected", async () => {
    const user = userEvent.setup();
    const { dialog } = await open("sources_idle", noKey);
    await user.click(within(store(dialog, "steam")).getByRole("button", { name: "Connect" }));
    const keys = await screen.findByRole("dialog", { name: "Connect Steam" });
    await user.click(within(keys).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Connect Steam" })).toBeNull());
    expect(within(store(dialog, "steam")).getByRole("button", { name: "Connect" })).toBeInTheDocument();
  });

  it("on a phone, Connect opens the Steam dialog too, never the Steam window or the QR code", async () => {
    const user = userEvent.setup();
    const qrStart = vi.fn(() => Promise.resolve(qrWaiting as SteamQrView));
    const { dialog, api } = await open("sources_idle", {
      ...noKey,
      getPlatformHints: () => Promise.resolve({ deck: false, game_mode: false, on_battery: null, phone: true }),
      steamQrStart: qrStart,
    });
    const start = vi.spyOn(api, "steamLoginStart");
    await user.click(within(store(dialog, "steam")).getByRole("button", { name: "Connect" }));
    expect(await screen.findByRole("dialog", { name: "Connect Steam" })).toBeInTheDocument();
    expect(start).not.toHaveBeenCalled();
    expect(qrStart).not.toHaveBeenCalled();
  });

  it("a failed Steam's Retry opens the Steam dialog", async () => {
    const user = userEvent.setup();
    const failed = async () => {
      const view = await fixtureApi().getFirstRunView();
      return { ...view, stores: { ...view.stores, tiles: view.stores.tiles.map((t) => (t.id === "steam" ? { ...t, state: "failed" as const, status: "Can't connect.", line: { ...t.line, state: "failed" as const, text: "Can't connect.", action: { kind: "retry" as const, label: "Retry" } } } : t)) } };
    };
    const { dialog, api } = await open("sources_idle", { ...noKey, getFirstRunView: failed });
    const start = vi.spyOn(api, "steamLoginStart");
    await user.click(within(store(dialog, "steam")).getByRole("button", { name: "Retry" }));
    expect(await screen.findByRole("dialog", { name: "Connect Steam" })).toBeInTheDocument();
    expect(start).not.toHaveBeenCalled();
  });
});

describe("Stores: Steam window and QR code, when Rust offers them", () => {
  it("when Rust offers the QR code, Connect shows it first, with the Steam window and the key as the other ways", async () => {
    const user = userEvent.setup();
    const quick = (v: SteamQrView): SteamQrView => ({ ...v, poll_ms: v.poll_ms > 0 ? 5 : 0 });
    let approve: ((v: SteamQrView) => void) | null = null;
    const { dialog, api } = await open("sources_idle", {
      ...withQr(),
      steamQrStart: () => Promise.resolve(quick(qrWaiting as SteamQrView)),
      steamQrPoll: () => new Promise<SteamQrView>((resolve) => (approve = resolve)),
    });
    expect(within(store(dialog, "steam")).queryByText(WARNING)).toBeNull();
    vi.spyOn(api, "getFirstRunView").mockResolvedValue(await signedIn());
    await user.click(within(store(dialog, "steam")).getByRole("button", { name: "Connect" }));
    const tile = store(dialog, "steam");
    expect(await within(tile).findByText("Scan with the Steam app")).toBeInTheDocument();
    expect(within(tile).getByRole("button", { name: "Use the Steam window instead" })).toBeInTheDocument();
    expect(within(tile).getByRole("button", { name: "Use a key instead" })).toBeInTheDocument();
    expect(within(tile).queryByRole("button", { name: "Use a profile name instead" })).toBeNull();
    await waitFor(() => expect(approve).not.toBeNull());
    await act(async () => approve?.(quick(qrDone as SteamQrView)));
    expect(await within(dialog).findByText("Found 1,032 games")).toBeInTheDocument();
    expect(within(dialog).queryByText("Scan with the Steam app")).toBeNull();
  });

  it("opens the Steam window, waits, offers the key, and Cancel closes it without connecting", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open("sources_idle", withWindow());
    const start = vi.spyOn(api, "steamLoginStart").mockResolvedValue(undefined);
    const cancel = vi.spyOn(api, "steamLoginCancel");
    await user.click(within(store(dialog, "steam")).getByRole("button", { name: "Connect" }));
    expect(await within(dialog).findByText("Waiting for the Steam window")).toBeInTheDocument();
    expect(start).toHaveBeenCalledTimes(1);
    expect(within(dialog).getByRole("button", { name: "Use a key instead" })).toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: "Use a profile name instead" })).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(within(dialog).queryByText("Waiting for the Steam window")).not.toBeInTheDocument());
    expect(cancel).toHaveBeenCalled();
    expect(within(store(dialog, "steam")).getByRole("button", { name: "Connect" })).toBeInTheDocument();
  });

  it("Use a key instead closes the Steam window and opens the key dialog", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open("sources_idle", { ...withWindow(), ...noKey });
    vi.spyOn(api, "steamLoginStart").mockResolvedValue(undefined);
    const cancel = vi.spyOn(api, "steamLoginCancel");
    await user.click(within(store(dialog, "steam")).getByRole("button", { name: "Connect" }));
    await user.click(await within(dialog).findByRole("button", { name: "Use a key instead" }));
    expect(await screen.findByRole("dialog", { name: "Connect Steam" })).toBeInTheDocument();
    await waitFor(() => expect(cancel).toHaveBeenCalled());
  });

  it("a signed-in answer from the window refreshes the screen to the found games", async () => {
    const user = userEvent.setup();
    let emit: (r: StoreConnected) => void = () => {};
    const { dialog, api } = await open("sources_idle", {
      ...withWindow(),
      steamLoginStart: () => Promise.resolve(),
      onStoreConnected: (cb) => {
        emit = cb;
        return () => {};
      },
    });
    vi.spyOn(api, "getFirstRunView")
      .mockImplementationOnce(() => withWindow().getFirstRunView!())
      .mockResolvedValue(await signedIn());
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
      const view = await withWindow().getFirstRunView!();
      return { ...view, stores: { ...view.stores, tiles: view.stores.tiles.map((t) => (t.id === "steam" ? { ...t, private_games: true } : t)) } };
    };
    const { dialog, api } = await open("sources_idle", {
      getFirstRunView: privateView,
      steamLoginStart: () => Promise.resolve(),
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

  it("when the window cannot open, the tile says so and offers Pair a device", async () => {
    const user = userEvent.setup();
    const { dialog } = await open("sources_idle", { ...withWindow(), steamLoginStart: () => Promise.reject(new Error("no window")) });
    await user.click(within(store(dialog, "steam")).getByRole("button", { name: "Connect" }));
    expect(await within(dialog).findByText("This device can't open the Steam sign-in. Sign in on another device, then sync.")).toBeInTheDocument();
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
    expect(within(store(failed.dialog, "epic")).getByText("Can't connect.")).toBeInTheDocument();
    expect(within(store(failed.dialog, "epic")).getByRole("button", { name: "Retry" })).toBeInTheDocument();
    failed.unmount();
    const locked = await open("sources_locked");
    expect(within(store(locked.dialog, "epic")).getByText("Keyring locked. Unlock it, then retry.")).toBeInTheDocument();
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
    expect(within(dialog).getAllByText("Needs the internet")).toHaveLength(7);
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

describe("Stores: consoles, devices, suggestions and the price key", () => {
  it("lists itch.io, Xbox, PlayStation and Nintendo with Experimental on the last two, and the pairing card last", async () => {
    const { dialog } = await open("sources_other_connected");
    expect(within(dialog).getByRole("heading", { name: "Where do you play?" })).toBeInTheDocument();
    expect(Array.from(dialog.querySelectorAll(".fr-store")).map((r) => r.getAttribute("data-store"))).toEqual(["steam", "epic", "gog", "itch", "xbox", "playstation", "nintendo", "pair"]);
    expect(within(store(dialog, "playstation")).getByText("Experimental")).toBeInTheDocument();
    expect(within(store(dialog, "nintendo")).getByText("Experimental")).toBeInTheDocument();
    expect(within(store(dialog, "itch")).queryByText("Experimental")).not.toBeInTheDocument();
    expect(dialog.querySelectorAll(".fr-stores")[1]!.lastElementChild).toBe(store(dialog, "pair"));
    expect(within(store(dialog, "pair")).getByText("Your phone or another computer")).toBeInTheDocument();
    expect(within(store(dialog, "pair")).getByRole("button", { name: "Show a code" })).toBeInTheDocument();
    expect(within(store(dialog, "pair")).getByRole("button", { name: "Enter a code" })).toBeInTheDocument();
    const prices = dialog.querySelector<HTMLElement>(".fr-prices")!;
    expect(within(prices).getByText("Prices")).toBeInTheDocument();
    expect(within(prices).getByRole("button", { name: /^(Add a price key|Change)$/ })).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: /^Continue/ })).toBeEnabled();
    expect(within(dialog).getByRole("button", { name: "Skip for now" })).toBeInTheDocument();
  });

  it("a connected Experimental source has an on/off switch and turning it off keeps the sign-in", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open("sources_other_off");
    const off = vi.spyOn(api, "setConnectorOff");
    const sw = within(store(dialog, "playstation")).getByRole("switch", { name: "Use PlayStation" });
    expect(sw).toHaveAttribute("aria-checked", "false");
    expect(within(store(dialog, "playstation")).getByText("Refreshing paused")).toBeInTheDocument();
    await user.click(sw);
    await waitFor(() => expect(off).toHaveBeenCalledWith("playstation", false));
  });

  it("a source turned off by Moth has no switch and a Why? popover", async () => {
    const user = userEvent.setup();
    const { dialog } = await open("sources_other_moth_off");
    const row = store(dialog, "playstation");
    expect(within(row).queryByRole("switch")).not.toBeInTheDocument();
    await user.click(within(row).getByRole("button", { name: "Why?" }));
    expect(await within(row).findByText(/Moth can't read PlayStation anymore/)).toBeInTheDocument();
  });

  it("the shared-folder suggestion: Use it syncs through the folder; Not now hides it for this first run", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open("sources_other_folder");
    const use = vi.spyOn(api, "syncUseDetectedFolder").mockResolvedValue(undefined as never);
    const card = within(dialog).getByTestId("folder-suggestion");
    expect(within(card).getByText("Moth found a Dropbox folder. Use it to sync your devices?")).toBeInTheDocument();
    await user.click(within(card).getByRole("button", { name: "Use it" }));
    await waitFor(() => expect(use).toHaveBeenCalledTimes(1));
    await user.click(within(card).getByRole("button", { name: "Not now" }));
    expect(within(dialog).queryByTestId("folder-suggestion")).not.toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Skip for now" }));
    await within(dialog).findByRole("heading", { name: "Hours a week" });
    await user.click(within(dialog).getByRole("button", { name: "Back" }));
    await within(dialog).findByRole("heading", { name: "Where do you play?" });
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
    await user.click(within(store(dialog, "pair")).getByRole("button", { name: "Show a code" }));
    const pair = await screen.findByRole("dialog", { name: "Pair another device" });
    await user.click(await within(pair).findByRole("button", { name: /^Show a code on this device/ }));
    expect(await within(pair).findByTestId("pair-code")).toHaveTextContent("K7QM-2XDF");
  });

  it("offline: the sources dim and say they need the internet, pairing still works", async () => {
    vi.spyOn(window.navigator, "onLine", "get").mockReturnValue(false);
    const { dialog } = await open("sources_idle");
    expect(within(dialog).getByRole("status")).toHaveTextContent("You're offline.");
    expect(within(dialog).getAllByText("Needs the internet").length).toBeGreaterThan(0);
    expect(within(dialog).queryByRole("button", { name: "Connect" })).not.toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Show a code" })).toBeEnabled();
    expect(within(dialog).getByRole("button", { name: /^Continue/ })).toBeEnabled();
  });
});

describe("Stores: the Steam window survives other state changes, when Rust offers it", () => {
  it("a sync-scope change (new callbacks) neither cancels nor restarts the Steam window", async () => {
    const { Stores } = await import("./Stores");
    const { SyncContext } = await import("../../shell/sync");
    vi.stubGlobal("location", { ...window.location, search: "?firstrun=sources_idle" });
    const api = fixtureApi();
    const shipped = await api.getFirstRunView();
    const view = { ...shipped, stores: { ...shipped.stores, steam_fallback: { ...shipped.stores.steam_fallback, window: true } } };
    const copy = await api.getFirstRunCopy();
    const start = vi.spyOn(api, "steamLoginStart").mockResolvedValue(undefined);
    const cancel = vi.spyOn(api, "steamLoginCancel");
    const ui = (scope: "all" | null, onConnected: (s: string) => void) => (
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <SyncContext.Provider value={{ scope, progress: null, copy: null, start: () => {}, cancel: () => {} }}>
            <Stores copy={copy} view={view} hidden={new Set()} onHide={() => {}} onBack={() => {}} onNext={() => {}} onConnected={onConnected} onChanged={() => {}} />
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
