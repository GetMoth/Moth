import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { MothApi } from "../../api/MothApi";
import type { SteamQrView } from "../../bindings/SteamQrView";
import type { SyncSummary } from "../../bindings/SyncSummary";
import waiting from "../../api/fixtures/first_run/steam_qr_waiting.json";
import scanned from "../../api/fixtures/first_run/steam_qr_scanned.json";
import expired from "../../api/fixtures/first_run/steam_qr_expired.json";
import done from "../../api/fixtures/first_run/steam_qr_done.json";
import steamReconnect from "../../api/fixtures/settings/steam-setup-reconnect.json";
import steamPrivate from "../../api/fixtures/settings/steam-setup-private.json";
import steamIdle from "../../api/fixtures/settings/steam-setup-idle.json";
import steamNeedsKey from "../../api/fixtures/settings/steam-setup-needs-key.json";
import steamProfile from "../../api/fixtures/settings/steam-setup-profile.json";
import type { SteamSetup } from "../../bindings/SteamSetup";
import { renderApp, testApi } from "../../testApp";
import { forgetSettingsGroup } from "./target";
import { focusables } from "../../shell/spatialNav";

beforeEach(() => forgetSettingsGroup());

/** A scene with a short poll, so the test does not wait the fixture's two seconds. */
const quick = (view: unknown): SteamQrView => ({ ...(view as SteamQrView), poll_ms: (view as SteamQrView).poll_ms > 0 ? 5 : 0 });

async function steamRow() {
  return (await screen.findByText("Steam", { selector: ".st-row-label" })).closest<HTMLElement>(".st-row")!;
}

async function disconnectedApi() {
  const base = testApi();
  await base.disconnectStore("steam");
  return base;
}

/** The Settings view as Rust gives it with the QR sign-in on (`STEAM_QR_SHIPPED`): Steam's flow is `steam_qr`, no warning. */
const qrOn = (base: MothApi) => () =>
  base.getSettingsView().then((v) => ({
    ...v,
    stores: { ...v.stores, rows: v.stores.rows.map((r) => (r.id === "steam" ? { ...r, connect_flow: "steam_qr" as const, steam_connect: r.steam_connect && { ...r.steam_connect, warning: null } } : r)) },
  }));

const WARNING = "Moth doesn't sign in to your Steam account. Steam's security can treat third-party sign-ins as a stolen session.";
const GUARD_LINE = "Steam only gives a key to accounts with Steam Guard on the phone.";

/** The Settings view as Rust gives it with the profile route on (`STEAM_PROFILE_SHIPPED`, off since 2026-12-05): `steam_profile`. */
const profileOn = (base: MothApi) => () =>
  base.getSettingsView().then((v) => ({ ...v, stores: { ...v.stores, rows: v.stores.rows.map((r) => (r.id === "steam" ? { ...r, connect_flow: "steam_profile" as const } : r)) } }));

/** The Settings view as Rust gives it with the Steam window on (`STEAM_WINDOW_SHIPPED`): Steam's flow is `steam_window`. */
const windowOn = (base: MothApi) => () =>
  base.getSettingsView().then((v) => ({ ...v, stores: { ...v.stores, rows: v.stores.rows.map((r) => (r.id === "steam" ? { ...r, connect_flow: "steam_window" as const } : r)) } }));

describe("Steam Connect in Settings with the key", () => {
  it("Connect opens the key dialog with the steps, the Steam Guard line and the SteamID help link; no profile name, window or QR code", async () => {
    const user = userEvent.setup();
    const base = await disconnectedApi();
    const steamQrStart = vi.fn(() => Promise.resolve(quick(waiting)));
    const steamLoginStart = vi.fn(() => Promise.resolve());
    const steamConnectProfile = vi.fn(base.steamConnectProfile);
    const openLink = vi.fn(() => Promise.resolve());
    renderApp("settings", { getSettingsView: base.getSettingsView, getSteamSetup: base.getSteamSetup, steamQrStart, steamLoginStart, steamConnectProfile, openLink });
    await user.click(within(await steamRow()).getByRole("button", { name: "Connect" }));
    const dialog = await screen.findByRole("dialog", { name: "Connect Steam" });
    expect(within(dialog).queryByRole("radiogroup")).toBeNull();
    expect(within(dialog).queryByLabelText("Steam profile name or ID")).toBeNull();
    expect(within(dialog).queryByText(/profile name/i)).toBeNull();
    expect(within(dialog).getByText("Moth reads your library with a Steam Web API key and your SteamID. The key stays on this device.")).toBeInTheDocument();
    expect(within(dialog).getByTestId("steam-guard")).toHaveTextContent(GUARD_LINE);
    expect(within(dialog).getByLabelText("Web API key")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Where do I find this?" }));
    expect(openLink).toHaveBeenCalledTimes(1);
    expect(screen.queryByText("Waiting for the Steam window")).toBeNull();
    expect(steamLoginStart).not.toHaveBeenCalled();
    expect(steamQrStart).not.toHaveBeenCalled();
    expect(steamConnectProfile).not.toHaveBeenCalled();
  });

  it("saving the key connects Steam and refreshes it", async () => {
    const user = userEvent.setup();
    const base = await disconnectedApi();
    const setSteamCredentials = vi.spyOn(base, "setSteamCredentials");
    const syncStore = vi.fn(() => new Promise<SyncSummary>(() => undefined));
    renderApp("settings", { getSettingsView: base.getSettingsView, getSteamSetup: base.getSteamSetup, setSteamCredentials, syncStore });
    await user.click(within(await steamRow()).getByRole("button", { name: "Connect" }));
    const dialog = await screen.findByRole("dialog", { name: "Connect Steam" });
    expect(within(dialog).getByText(WARNING)).toBeInTheDocument();
    expect(within(dialog).getByTestId("steam-key-guide").querySelectorAll(":scope > li")).toHaveLength(4);
    await user.type(within(dialog).getByLabelText("Web API key"), "0123456789ABCDEF0123456789ABCDEF");
    await user.type(within(dialog).getByLabelText("SteamID (the 17-digit number)"), "76561198000000000");
    await user.click(within(dialog).getByRole("button", { name: "Connect Steam" }));
    await waitFor(() => expect(setSteamCredentials).toHaveBeenCalledWith("0123456789ABCDEF0123456789ABCDEF", "76561198000000000"));
    await waitFor(() => expect(syncStore).toHaveBeenCalledWith("steam"));
  });

  it("Change key opens the key dialog and Reconnect opens it again with one line on why", async () => {
    const user = userEvent.setup();
    const base = testApi();
    const steamLoginStart = vi.fn(() => Promise.resolve());
    const expired = () =>
      base.getSettingsView().then((v) => ({
        ...v,
        stores: {
          ...v.stores,
          rows: v.stores.rows.map((r) => (r.id === "steam" && r.line ? { ...r, line: { ...r.line, state: "login_expired" as const, text: "Steam sign-in expired.", action: { kind: "reconnect" as const, label: "Reconnect" } } } : r)),
        },
      }));
    const reconnect = steamReconnect as SteamSetup;
    let refused = false;
    const getSteamSetup = () => (refused ? Promise.resolve(reconnect) : base.getSteamSetup());
    renderApp("settings", { getSettingsView: expired, getSteamSetup, steamLoginStart });
    await user.click(within(await steamRow()).getByRole("button", { name: "Change key" }));
    const change = await screen.findByRole("dialog", { name: "Change Steam key" });
    expect(within(change).getByText(WARNING)).toBeInTheDocument();
    await user.click(within(change).getByRole("button", { name: "Done" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Change Steam key" })).toBeNull());
    refused = true;
    await user.click(within(await steamRow()).getByRole("button", { name: "Reconnect" }));
    const again = await screen.findByRole("dialog", { name: "Reconnect Steam" });
    expect(within(again).getByTestId("steam-why")).toHaveTextContent("Steam stopped accepting the saved key. Add a key to connect again.");
    expect(within(again).getByTestId("steam-why")).not.toHaveTextContent("play time");
    expect(within(again).queryByRole("radiogroup")).toBeNull();
    expect(within(again).getByLabelText("Web API key")).toBeInTheDocument();
    expect(within(again).queryByText(/is connected with key/)).toBeNull();
    expect(within(again).queryByRole("status")).toBeNull();
    expect(within(again).getByRole("button", { name: "Cancel" })).toBeInTheDocument();
    expect(within(again).queryByRole("button", { name: "Done" })).toBeNull();
    expect(steamLoginStart).not.toHaveBeenCalled();
  });

  it("a Steam linked by profile name with no key reads Needs a Web API key, and Connect opens Reconnect with the SteamID filled in", async () => {
    const user = userEvent.setup();
    const base = await disconnectedApi();
    const needsKey = () =>
      base.getSettingsView().then((v) => ({
        ...v,
        stores: { ...v.stores, rows: v.stores.rows.map((r) => (r.id === "steam" && r.line ? { ...r, sub: "Needs a Web API key", line: { ...r.line, text: "Needs a Web API key" } } : r)) },
      }));
    const setSteamCredentials = vi.spyOn(base, "setSteamCredentials");
    const steamConnectProfile = vi.fn(base.steamConnectProfile);
    renderApp("settings", { getSettingsView: needsKey, getSteamSetup: () => Promise.resolve(steamNeedsKey as SteamSetup), setSteamCredentials, steamConnectProfile, syncStore: () => new Promise<SyncSummary>(() => undefined) });
    const row = await steamRow();
    expect(within(row).getAllByText("Needs a Web API key").length).toBeGreaterThan(0);
    await user.click(within(row).getByRole("button", { name: "Connect" }));
    const dialog = await screen.findByRole("dialog", { name: "Reconnect Steam" });
    expect(within(dialog).getByTestId("steam-why")).toHaveTextContent("Steam needs a Web API key now. Add a key to connect again.");
    expect(within(dialog).getByLabelText("SteamID (the 17-digit number)")).toHaveValue("76561198000000000");
    expect(within(dialog).queryByLabelText("Steam profile name or ID")).toBeNull();
    await user.type(within(dialog).getByLabelText("Web API key"), "0123456789ABCDEF0123456789ABCDEF");
    await user.click(within(dialog).getByRole("button", { name: "Connect Steam" }));
    await waitFor(() => expect(setSteamCredentials).toHaveBeenCalledWith("0123456789ABCDEF0123456789ABCDEF", "76561198000000000"));
    expect(steamConnectProfile).not.toHaveBeenCalled();
  });

  it("with the profile route on, a private profile shows the privacy box above the profile form, so another name can still be typed, and the key way stays open", async () => {
    const user = userEvent.setup();
    const base = await disconnectedApi();
    const openLink = vi.fn(() => Promise.resolve());
    const steamConnectProfile = vi.fn(() => Promise.resolve({ store: "steam", ok: true, message: "Steam connected." }));
    renderApp("settings", { getSettingsView: profileOn(base), getSteamSetup: () => Promise.resolve(steamPrivate as SteamSetup), openLink, steamConnectProfile });
    await user.click(within(await steamRow()).getByRole("button", { name: "Connect" }));
    const dialog = await screen.findByRole("dialog", { name: "Connect Steam" });
    const box = within(dialog).getByTestId("steam-private");
    expect(within(box).getByText("Steam can't see your games yet")).toBeInTheDocument();
    await user.click(within(box).getByRole("button", { name: "Open Steam privacy settings" }));
    expect(openLink).toHaveBeenCalledWith("https://steamcommunity.com/my/edit/settings?snapshot=true");
    expect(box.compareDocumentPosition(within(dialog).getByLabelText("Steam profile name or ID")) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    await user.type(within(dialog).getByLabelText("Steam profile name or ID"), "other-profile");
    await user.click(within(dialog).getByRole("button", { name: "Connect" }));
    await waitFor(() => expect(steamConnectProfile).toHaveBeenCalledWith("other-profile"));
    await user.click(within(dialog).getByRole("radio", { name: /Steam key/ }));
    expect(within(dialog).queryByTestId("steam-private")).toBeNull();
    expect(within(dialog).getByLabelText("Web API key")).toBeInTheDocument();
  });

  it("with the profile route on, Try again refreshes Steam, stays off while the refresh runs, then reads the Steam setup again and closes once Steam can see the games", async () => {
    const user = userEvent.setup();
    const base = await disconnectedApi();
    let visible = false;
    const getSteamSetup = vi.fn(() => Promise.resolve((visible ? steamIdle : steamPrivate) as SteamSetup));
    let finish: () => void = () => undefined;
    const syncStore = vi.fn(
      () =>
        new Promise<SyncSummary>((resolve) => {
          finish = () => {
            visible = true;
            void base.syncStore("steam").then(resolve);
          };
        }),
    );
    renderApp("settings", { getSettingsView: profileOn(base), getSteamSetup, syncStore });
    await user.click(within(await steamRow()).getByRole("button", { name: "Connect" }));
    const dialog = await screen.findByRole("dialog", { name: "Connect Steam" });
    const reads = getSteamSetup.mock.calls.length;
    await user.click(within(within(dialog).getByTestId("steam-private")).getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(syncStore).toHaveBeenCalledWith("steam"));
    const box = within(dialog).getByTestId("steam-private");
    await waitFor(() => expect(within(box).getByRole("button", { name: "Try again" })).toBeDisabled());
    expect(box).toHaveAttribute("aria-busy", "true");
    expect(screen.getByRole("dialog", { name: "Connect Steam" })).toBeInTheDocument();
    act(() => finish());
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Connect Steam" })).toBeNull());
    expect(getSteamSetup.mock.calls.length).toBeGreaterThan(reads);
  });

  it("with the profile route on, Try again keeps the dialog open with the privacy box while Steam still cannot see the games", async () => {
    const user = userEvent.setup();
    const base = await disconnectedApi();
    const getSteamSetup = vi.fn(() => Promise.resolve(steamPrivate as SteamSetup));
    renderApp("settings", { getSettingsView: profileOn(base), getSteamSetup, syncStore: () => base.syncStore("steam") });
    await user.click(within(await steamRow()).getByRole("button", { name: "Connect" }));
    const dialog = await screen.findByRole("dialog", { name: "Connect Steam" });
    const reads = getSteamSetup.mock.calls.length;
    await user.click(within(within(dialog).getByTestId("steam-private")).getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(getSteamSetup.mock.calls.length).toBeGreaterThan(reads));
    await waitFor(() => expect(within(dialog).getByRole("button", { name: "Try again" })).toBeEnabled());
    expect(screen.getByRole("dialog", { name: "Connect Steam" })).toBeInTheDocument();
    expect(within(dialog).getByTestId("steam-private")).toBeInTheDocument();
  });

  it("with the profile route on, the two ways are buttons the D-pad stops on, and A picks one", async () => {
    const user = userEvent.setup();
    const base = await disconnectedApi();
    renderApp("settings", { getSettingsView: profileOn(base), getSteamSetup: () => Promise.resolve(steamProfile as SteamSetup) });
    await user.click(within(await steamRow()).getByRole("button", { name: "Connect" }));
    const dialog = await screen.findByRole("dialog", { name: "Connect Steam" });
    const [profile, key] = within(dialog).getAllByRole("radio");
    const rect = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({ left: 0, top: 0, right: 100, bottom: 40, width: 100, height: 40, x: 0, y: 0, toJSON: () => ({}) });
    expect(focusables(dialog)).toEqual(expect.arrayContaining([profile, key]));
    rect.mockRestore();
    key!.focus();
    await user.keyboard("{Enter}");
    expect(key).toHaveAttribute("aria-checked", "true");
    expect(within(dialog).getByLabelText("Web API key")).toBeInTheDocument();
  });
});

describe("Steam Connect in Settings when Rust offers the Steam window", () => {
  it("opens the Steam window with the warning and the key as the other way, and never asks for a QR code", async () => {
    const user = userEvent.setup();
    const base = await disconnectedApi();
    const steamQrStart = vi.fn(() => Promise.resolve(quick(waiting)));
    const steamLoginStart = vi.fn(() => Promise.resolve());
    const steamLoginCancel = vi.fn(() => Promise.resolve());
    renderApp("settings", { getSettingsView: windowOn(base), getSteamSetup: base.getSteamSetup, steamQrStart, steamLoginStart, steamLoginCancel, onStoreConnected: () => () => undefined });
    await user.click(within(await steamRow()).getByRole("button", { name: "Connect" }));
    expect(await screen.findByText("Waiting for the Steam window")).toBeInTheDocument();
    expect(screen.getByText(WARNING)).toBeInTheDocument();
    expect(steamLoginStart).toHaveBeenCalledTimes(1);
    expect(screen.queryByText("Other ways")).toBeNull();
    expect(screen.queryByText(/Steam app/)).toBeNull();
    await user.click(screen.getByRole("button", { name: "Use a key instead" }));
    const dialog = await screen.findByRole("dialog", { name: "Connect Steam" });
    expect(within(dialog).getByText(WARNING)).toBeInTheDocument();
    await waitFor(() => expect(steamLoginCancel).toHaveBeenCalled());
    expect(steamQrStart).not.toHaveBeenCalled();
  });

  it("Cancel closes the Steam window", async () => {
    const user = userEvent.setup();
    const base = await disconnectedApi();
    const steamLoginCancel = vi.fn(() => Promise.resolve());
    renderApp("settings", { getSettingsView: windowOn(base), steamLoginStart: () => Promise.resolve(), steamLoginCancel, onStoreConnected: () => () => undefined });
    await user.click(within(await steamRow()).getByRole("button", { name: "Connect" }));
    await user.click(await screen.findByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(steamLoginCancel).toHaveBeenCalled());
    expect(screen.queryByText("Waiting for the Steam window")).toBeNull();
    expect(screen.queryByText(WARNING)).toBeNull();
  });
});

describe("Steam sign-in by QR code in Settings, when Rust offers it", () => {
  it("Connect shows the code first, then confirm on the phone, then Rust's toast and a Steam refresh", async () => {
    const user = userEvent.setup();
    const base = await disconnectedApi();
    const steamQrStart = vi.fn(() => Promise.resolve(quick(waiting)));
    const pending: ((v: SteamQrView) => void)[] = [];
    const steamQrPoll = vi.fn(() => new Promise<SteamQrView>((resolve) => pending.push(resolve)));
    const answer = async (v: unknown) => {
      await waitFor(() => expect(pending).toHaveLength(1));
      act(() => pending.shift()!(quick(v)));
    };
    const syncStore = vi.fn(() => new Promise<SyncSummary>(() => undefined));
    renderApp("settings", { getSettingsView: qrOn(base), steamQrStart, steamQrPoll, syncStore });
    await user.click(within(await steamRow()).getByRole("button", { name: "Connect" }));
    expect(await screen.findByRole("img", { name: "Scan with the Steam app" })).toBeInTheDocument();
    expect(screen.getByText("In the Steam app, open Steam Guard and scan this code.")).toBeInTheDocument();
    await answer(scanned);
    expect(await screen.findByText("Confirm on your phone.")).toBeInTheDocument();
    expect(screen.queryByRole("img", { name: "Scan with the Steam app" })).toBeNull();
    await answer(done);
    expect(await screen.findByText("Steam connected.")).toBeInTheDocument();
    await waitFor(() => expect(syncStore).toHaveBeenCalledWith("steam"));
    expect(steamQrStart).toHaveBeenCalledTimes(1);
    expect(screen.queryByText("Confirm on your phone.")).toBeNull();
  });

  it("an expired code offers New code, which asks Steam for another", async () => {
    const user = userEvent.setup();
    const base = await disconnectedApi();
    const steamQrStart = vi.fn(() => Promise.resolve(quick(waiting)));
    const steamQrPoll = vi.fn(() => Promise.resolve(quick(expired)));
    renderApp("settings", { getSettingsView: qrOn(base), steamQrStart, steamQrPoll });
    await user.click(within(await steamRow()).getByRole("button", { name: "Connect" }));
    expect(await screen.findByText("Code expired.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "New code" }));
    await waitFor(() => expect(steamQrStart).toHaveBeenCalledTimes(2));
  });

  it("Cancel drops the sign-in, and the key and the Steam window stay as the other ways", async () => {
    const user = userEvent.setup();
    const base = await disconnectedApi();
    const steamQrCancel = vi.fn(() => Promise.resolve());
    const steamLoginStart = vi.fn(() => Promise.resolve());
    renderApp("settings", { getSettingsView: qrOn(base), getSteamSetup: base.getSteamSetup, steamQrStart: () => Promise.resolve(quick(waiting)), steamQrCancel, steamLoginStart, onStoreConnected: () => () => undefined });
    await user.click(within(await steamRow()).getByRole("button", { name: "Connect" }));
    await user.click(await screen.findByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(steamQrCancel).toHaveBeenCalled());
    expect(screen.queryByText("Scan with the Steam app")).toBeNull();

    await user.click(within(await steamRow()).getByRole("button", { name: "Connect" }));
    expect(await screen.findByText("Other ways")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Use the Steam window instead" }));
    expect(await screen.findByText("Waiting for the Steam window")).toBeInTheDocument();
    expect(steamLoginStart).toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Cancel" }));

    await user.click(within(await steamRow()).getByRole("button", { name: "Connect" }));
    await user.click(await screen.findByRole("button", { name: "Use a key instead" }));
    expect(await screen.findByRole("dialog", { name: "Connect Steam" })).toBeInTheDocument();
  });

  it("a start Steam refuses closes with Rust's words", async () => {
    const user = userEvent.setup();
    const base = await disconnectedApi();
    renderApp("settings", { getSettingsView: qrOn(base), steamQrStart: () => Promise.reject(new Error("Moth is deleting its data, so this was stopped.")) });
    await user.click(within(await steamRow()).getByRole("button", { name: "Connect" }));
    expect(await screen.findByText("Moth is deleting its data, so this was stopped.")).toBeInTheDocument();
    expect(screen.queryByText("Other ways")).toBeNull();
  });
});
