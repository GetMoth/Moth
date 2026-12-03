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
import { renderApp, testApi } from "../../testApp";
import { forgetSettingsGroup } from "./target";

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
const KEY_INTRO = "Moth reads your library with a Steam Web API key and your SteamID. The key stays on this device.";
const PROFILE_INTRO = "Moth reads your public Steam profile, with no sign-in and no key. Play time shows where your profile shares it.";
const GUARD_LINE = "Steam only gives a key to accounts with Steam Guard on the phone. If it blocks you, use your profile name instead.";

/** The Settings view as Rust gives it with the Steam window on (`STEAM_WINDOW_SHIPPED`): Steam's flow is `steam_window`. */
const windowOn = (base: MothApi) => () =>
  base.getSettingsView().then((v) => ({ ...v, stores: { ...v.stores, rows: v.stores.rows.map((r) => (r.id === "steam" ? { ...r, connect_flow: "steam_window" as const } : r)) } }));

describe("Steam Connect in Settings with a profile name or the key", () => {
  it("Connect opens the profile name first, with the key as the other choice, and no window or QR code", async () => {
    const user = userEvent.setup();
    const base = await disconnectedApi();
    const steamQrStart = vi.fn(() => Promise.resolve(quick(waiting)));
    const steamLoginStart = vi.fn(() => Promise.resolve());
    renderApp("settings", { getSettingsView: base.getSettingsView, getSteamSetup: base.getSteamSetup, steamQrStart, steamLoginStart });
    await user.click(within(await steamRow()).getByRole("button", { name: "Connect" }));
    const dialog = await screen.findByRole("dialog", { name: "Connect Steam" });
    expect(within(dialog).getByText(PROFILE_INTRO)).toBeInTheDocument();
    expect(within(dialog).getByLabelText("Steam profile name or ID")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Use a key instead" })).toBeInTheDocument();
    expect(screen.queryByText("Waiting for the Steam window")).toBeNull();
    expect(steamLoginStart).not.toHaveBeenCalled();
    expect(steamQrStart).not.toHaveBeenCalled();
  });

  it("a profile name connects Steam with no key and refreshes it", async () => {
    const user = userEvent.setup();
    const base = await disconnectedApi();
    const steamConnectProfile = vi.fn(() => Promise.resolve({ store: "steam", ok: true, message: "Steam connected." }));
    const setSteamCredentials = vi.fn(base.setSteamCredentials);
    const syncStore = vi.fn(() => new Promise<SyncSummary>(() => undefined));
    renderApp("settings", { getSettingsView: base.getSettingsView, getSteamSetup: base.getSteamSetup, steamConnectProfile, setSteamCredentials, syncStore });
    await user.click(within(await steamRow()).getByRole("button", { name: "Connect" }));
    const dialog = await screen.findByRole("dialog", { name: "Connect Steam" });
    await user.type(within(dialog).getByLabelText("Steam profile name or ID"), "some-profile");
    await user.click(within(dialog).getByRole("button", { name: "Connect" }));
    await waitFor(() => expect(steamConnectProfile).toHaveBeenCalledWith("some-profile"));
    await waitFor(() => expect(syncStore).toHaveBeenCalledWith("steam"));
    expect(setSteamCredentials).not.toHaveBeenCalled();
  });

  it("the key dialog carries the short guide and the Steam Guard line, and saving the key connects Steam and refreshes it", async () => {
    const user = userEvent.setup();
    const base = await disconnectedApi();
    const setSteamCredentials = vi.spyOn(base, "setSteamCredentials");
    const syncStore = vi.fn(() => new Promise<SyncSummary>(() => undefined));
    renderApp("settings", { getSettingsView: base.getSettingsView, getSteamSetup: base.getSteamSetup, setSteamCredentials, syncStore });
    await user.click(within(await steamRow()).getByRole("button", { name: "Connect" }));
    await user.click(await screen.findByRole("button", { name: "Use a key instead" }));
    const dialog = await screen.findByRole("dialog", { name: "Connect Steam" });
    expect(within(dialog).getByText(KEY_INTRO)).toBeInTheDocument();
    expect(within(dialog).getByText(WARNING)).toBeInTheDocument();
    expect(within(dialog).getByTestId("steam-key-guide").querySelectorAll("li")).toHaveLength(5);
    expect(within(dialog).getByText(GUARD_LINE)).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText("Web API key"), "0123456789ABCDEF0123456789ABCDEF");
    await user.type(within(dialog).getByLabelText("SteamID (the 17-digit number)"), "76561198000000000");
    await user.click(within(dialog).getByRole("button", { name: "Connect Steam" }));
    await waitFor(() => expect(setSteamCredentials).toHaveBeenCalledWith("0123456789ABCDEF0123456789ABCDEF", "76561198000000000"));
    await waitFor(() => expect(syncStore).toHaveBeenCalledWith("steam"));
  });

  it("Change key opens the key dialog and Reconnect the two choices again", async () => {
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
    renderApp("settings", { getSettingsView: expired, getSteamSetup: base.getSteamSetup, steamLoginStart });
    await user.click(within(await steamRow()).getByRole("button", { name: "Change key" }));
    const change = await screen.findByRole("dialog", { name: "Change Steam key" });
    expect(within(change).getByText(WARNING)).toBeInTheDocument();
    await user.click(within(change).getByRole("button", { name: "Done" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Change Steam key" })).toBeNull());
    await user.click(within(await steamRow()).getByRole("button", { name: "Reconnect" }));
    const again = await screen.findByRole("dialog", { name: "Connect Steam" });
    expect(within(again).getByLabelText("Steam profile name or ID")).toBeInTheDocument();
    expect(within(again).getByRole("button", { name: "Use a key instead" })).toBeInTheDocument();
    expect(steamLoginStart).not.toHaveBeenCalled();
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
