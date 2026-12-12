import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DeleteResult } from "../../bindings/DeleteResult";
import type { SyncProgress } from "../../bindings/SyncProgress";
import type { SyncSummary } from "../../bindings/SyncSummary";
import type { MothApi } from "../../api/MothApi";
import { ApiContext } from "../../api";
import { ToastProvider } from "../../components/Toast";
import { DisplayProvider } from "../../shell/DisplayProvider";
import { PrefsProvider } from "../../shell/PrefsProvider";
import { ShellProvider } from "../../shell/ShellProvider";
import { SyncProvider } from "../../shell/SyncProvider";
import { useShell } from "../../shell/context";
import { renderApp, testApi } from "../../testApp";
import { Settings } from "./Settings";
import { openDetail, openGroup } from "./settingsNav";
import { forgetSettingsGroup, takeSection, wantSection } from "./target";
import { steamExpanded } from "./steamExpanded.testkit";

beforeEach(() => forgetSettingsGroup());

afterEach(() => {
  forgetSettingsGroup();
  document.documentElement.removeAttribute("data-motion");
  document.documentElement.setAttribute("data-perf", "full");
  document.documentElement.removeAttribute("data-a11y");
  document.documentElement.style.removeProperty("--ui-zoom");
});

describe("Settings", () => {
  it("shows one group at a time from the sidebar, every section in exactly one group", async () => {
    renderApp("settings");
    await screen.findByRole("heading", { name: "Stores" });
    expect(screen.getByRole("heading", { name: "Settings" })).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Recording" })).toBeNull();
    const groups: Record<string, string[]> = {
      Profile: ["Profile", "Devices"],
      Stores: ["Stores"],
      Recording: ["Recording", "Where games come from"],
      Look: ["Look", "Library", "TV and controller"],
      "Plan & alerts": ["Plan & alerts", "Your week", "Notify me"],
      "Prices & covers": ["Prices & covers", "Prices", "Covers and lengths"],
      "Privacy & data": ["Privacy & data", "Data"],
      "Help & about": ["Help & about", "Guides", "Help", "About"],
    };
    for (const [group, headings] of Object.entries(groups)) {
      await openGroup(group);
      expect(screen.getByRole("button", { name: new RegExp(`^${group}`), current: "page" })).toBeInTheDocument();
      for (const name of headings) expect(screen.getAllByRole("heading", { name }).length).toBeGreaterThan(0);
    }
    expect(screen.queryByRole("heading", { name: "Appearance" })).toBeNull();
  }, 20000);

  it("lists every store: the experimental ones as rows, the ones with no API as chips under Log by hand", async () => {
    renderApp("settings");
    await screen.findByRole("heading", { name: "Stores" });
    for (const name of ["PlayStation", "Nintendo Switch"]) expect(await screen.findByText(name, { selector: ".st-row-label" })).toBeInTheDocument();
    const chips = screen.getByRole("list", { name: "Log by hand" });
    expect(within(chips).getAllByRole("listitem").map((li) => li.lastElementChild?.textContent)).toEqual(["Battle.net", "EA app", "Ubisoft Connect", "Amazon Games", "Humble", "Riot", "Google Play", "Apple Arcade", "Meta Quest"]);
    expect(screen.queryByRole("button", { name: "Show", expanded: false })).toBeNull();
  });

  it("a link to a section opens the group that holds it", async () => {
    wantSection("share");
    renderApp("settings");
    expect(await screen.findByRole("heading", { name: "Privacy & data" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Shared in your monthly recap/ })).toBeInTheDocument();
  });

  it("a pair request opens Sync status with pairing on top", async () => {
    wantSection("pair");
    renderApp("settings");
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
    expect(takeSection()).toBeNull();
  });

  it("marks a group that needs a look with Rust's words", async () => {
    window.history.pushState({}, "", "/?scene=settings-denied");
    try {
      renderApp("settings");
      const nav = await screen.findByRole("navigation", { name: "Settings groups" });
      expect(within(nav).getByRole("button", { name: /^Plan & alerts/ })).toHaveTextContent("Notifications are blocked");
      expect(within(nav).getByRole("button", { name: /^Look/ })).not.toHaveTextContent(/blocked/);
    } finally {
      window.history.pushState({}, "", "/");
    }
  });

  it("About shows the build, Rust's update status and copies the update command", async () => {
    const user = userEvent.setup();
    renderApp("settings");
    await openGroup("Help & about");
    await openDetail("Licences and data sources");
    const about = document.querySelector<HTMLElement>(".st-about-more")!;
    expect(within(about).getByText("This is the latest version")).toBeInTheDocument();
    expect(within(about).getByText("0123456")).toBeInTheDocument();
    expect(within(about).getByText("nix profile rollback")).toBeInTheDocument();
    await user.click(within(about).getByText("Update command"));
    await user.click(within(about).getByRole("button", { name: "Copy command" }));
    expect(await navigator.clipboard.readText()).toBe("moth-update");
    expect(await screen.findByText(/^Copied\./)).toBeInTheDocument();
  });

  it("a switch calls setSetting, shows Rust's toast with Undo, and Undo reverts it", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("settings");
    const setSetting = vi.spyOn(api, "setSetting");
    await openGroup("Plan & alerts");
    const sw = await screen.findByRole("switch", { name: "A followed game comes out" });
    expect(sw).toBeChecked();
    await user.click(sw);
    expect(setSetting).toHaveBeenCalledWith("notify_release_alerts", "off");
    const toast = await screen.findByRole("status");
    expect(within(toast).getByText("Saved.")).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("switch", { name: "A followed game comes out" })).not.toBeChecked());
    await user.click(within(toast).getByRole("button", { name: "Undo" }));
    await waitFor(() => expect(screen.getByRole("switch", { name: "A followed game comes out" })).toBeChecked());
  });

  it("Privacy has the crash-report offer switch instead of the old inert usage switch", async () => {
    renderApp("settings");
    await openGroup("Privacy & data");
    expect(await screen.findByRole("switch", { name: "Offer to report crashes" })).toBeChecked();
    expect(screen.queryByText(/Moth sends nothing yet/)).toBeNull();
  });

  it("Help sends a report through the one dialog and the old Report a bug entries are gone", async () => {
    const user = userEvent.setup();
    renderApp("settings");
    await openGroup("Help & about");
    expect(screen.getByText("2 problems in the last 30 days.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Report a bug" })).toBeNull();
    await user.click(within(screen.getByRole("heading", { name: "Help" }).closest("section")!).getByRole("button", { name: "Send a report" }));
    const dialog = await screen.findByRole("dialog", { name: "Send a report" });
    expect(within(dialog).getByTestId("report-about")).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Send a report" })).toBeNull());
  });

  it("Help sends a report or requests a feature from its own rows", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("settings");
    const feature = vi.spyOn(api, "openFeatureRequest");
    await openGroup("Help & about");
    const help = (await screen.findByRole("heading", { name: "Help" })).closest("section") as HTMLElement;
    await user.click(within(help).getByRole("button", { name: "Request a feature" }));
    expect(feature).toHaveBeenCalledOnce();
    await user.click(within(help).getByRole("button", { name: "Send a report" }));
    expect(await screen.findByRole("dialog", { name: "Send a report" })).toBeInTheDocument();
  });

  it("after a crash the next launch offers a report once, and Don't offer again tells Rust", async () => {
    const user = userEvent.setup();
    window.history.pushState({}, "", "/?scene=crash");
    try {
      const { api } = renderApp("tonight");
      const answer = vi.spyOn(api, "answerCrashOffer");
      const dialog = await screen.findByRole("dialog", { name: "Send a report" });
      expect(within(dialog).getByTestId("report-about")).toHaveTextContent("Moth closed unexpectedly");
      await user.click(within(dialog).getByRole("checkbox", { name: "Don't offer this again" }));
      await user.click(within(dialog).getByRole("button", { name: "Close" }));
      expect(answer).toHaveBeenCalledWith(true);
      await waitFor(() => expect(screen.queryByRole("dialog", { name: "Send a report" })).toBeNull());
    } finally {
      window.history.pushState({}, "", "/");
    }
  });

  it("says why detection is off and restarts the recorder from the row", async () => {
    const user = userEvent.setup();
    const base = testApi();
    const down = vi.fn(async () => {
      const view = await base.getSettingsView();
      for (const g of view.groups)
        for (const r of g.rows)
          if (r.key === "detect_games") r.alert = { text: "Off right now: recording isn't running. database is locked", action: "restart_watcher", action_label: "Restart" };
      return view;
    });
    const restartWatcher = vi.fn(() => Promise.resolve(null));
    renderApp("settings", { getSettingsView: down, restartWatcher });
    await openGroup("Recording");
    const alert = await screen.findByTestId("alert-detect_games");
    expect(alert).toHaveTextContent("recording isn't running");
    await user.click(within(alert).getByRole("button", { name: "Restart" }));
    expect(restartWatcher).toHaveBeenCalledOnce();
    await waitFor(() => expect(down.mock.calls.length).toBeGreaterThan(1));
  });

  it("Effects on Auto says which tier it picked, and a fixed choice applies right away", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("settings");
    const setSetting = vi.spyOn(api, "setSetting");
    await openGroup("Look");
    const group = await screen.findByRole("radiogroup", { name: "Effects" });
    expect(within(group).getByLabelText("Auto")).toBeChecked();
    expect(screen.getByTestId("effects-now")).toHaveTextContent(/^Right now: (Full|Balanced|Lite)\.$/);
    await user.click(within(group).getByLabelText("Low"));
    expect(setSetting).toHaveBeenCalledWith("effects", "lite");
    await waitFor(() => expect(document.documentElement.getAttribute("data-perf")).toBe("lite"));
    expect(screen.queryByTestId("effects-now")).toBeNull();
  });

  it("says when the system itself asks for reduced motion", async () => {
    const real = window.matchMedia;
    window.matchMedia = ((query: string) => ({ matches: query.includes("reduced-motion"), media: query, addEventListener: () => undefined, removeEventListener: () => undefined })) as unknown as typeof window.matchMedia;
    try {
      renderApp("settings");
      await openGroup("Look");
      expect(await screen.findByTestId("effects-now")).toHaveTextContent("Right now: Reduced (system setting).");
      expect(screen.getByText("Your system already asks for reduced motion.")).toBeInTheDocument();
    } finally {
      window.matchMedia = real;
    }
  });

  it("says why a handle can't be saved", async () => {
    const user = userEvent.setup();
    renderApp("settings");
    await openGroup("Profile");
    await user.click(await screen.findByRole("button", { name: "Edit" }));
    const field = within(await screen.findByTestId("handle-form")).getByRole("textbox");
    await user.clear(field);
    await user.type(field, "no spaces");
    expect(await screen.findByRole("alert")).toHaveTextContent(/^Handles use \d+ to \d+ letters/);
    expect(field).toHaveAttribute("aria-invalid", "true");
    await user.clear(field);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("Button prompts offers Auto and the four sets and saves the choice", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("settings");
    const setSetting = vi.spyOn(api, "setSetting");
    await openGroup("Look");
    const group = await screen.findByRole("radiogroup", { name: "Button prompts" });
    expect(within(group).getAllByRole("radio").map((r) => (r as HTMLInputElement).labels?.[0]?.textContent)).toEqual(["Auto", "Xbox", "PlayStation", "Steam Deck", "Switch"]);
    expect(within(group).getByLabelText("Auto")).toBeChecked();
    await user.click(within(group).getByLabelText("Steam Deck"));
    expect(setSetting).toHaveBeenCalledWith("button_prompts", "deck");
  });

  it("segments send the chosen value", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("settings");
    const setSetting = vi.spyOn(api, "setSetting");
    await openGroup("Look");
    const group = await screen.findByRole("radiogroup", { name: "Text size" });
    await user.click(within(group).getByLabelText("Large"));
    expect(setSetting).toHaveBeenCalledWith("text_scale", expect.any(String));
  });

  it("applies display settings live: reduce motion, high contrast, text size", async () => {
    const user = userEvent.setup();
    renderApp("settings");
    await openGroup("Look");
    await user.click(await screen.findByRole("switch", { name: "Reduce motion" }));
    await waitFor(() => expect(document.documentElement.getAttribute("data-motion")).toBe("reduce"));
    await user.click(screen.getByRole("switch", { name: "High contrast" }));
    await waitFor(() => expect(document.documentElement.getAttribute("data-a11y")).toBe("hc"));
    const group = screen.getByRole("radiogroup", { name: "Text size" });
    await user.click(within(group).getByLabelText("Large"));
    await waitFor(() => expect(document.documentElement.style.getPropertyValue("--ui-zoom")).toBe("1.12"));
  });

  it("the Steam dialog sends the key once and shows only the masked key afterwards", async () => {
    const user = userEvent.setup();
    const base = testApi();
    await base.disconnectStore("steam");
    const setSteamCredentials = vi.fn(base.setSteamCredentials);
    const syncStore = vi.fn(() => new Promise<SyncSummary>(() => undefined));
    renderApp("settings", { getSettingsView: base.getSettingsView, getSteamSetup: base.getSteamSetup, setSteamCredentials, syncStore });
    const row = (await screen.findByText("Steam", { selector: ".st-row-label" })).closest<HTMLElement>(".st-row")!;
    await user.click(within(row).getByRole("button", { name: "Connect" }));
    const dialog = await screen.findByRole("dialog", { name: "Connect Steam" });
    expect(within(dialog).queryByRole("radio")).toBeNull();
    expect(within(dialog).getByLabelText("Steam Web API key page")).toHaveValue("https://steamcommunity.com/dev/apikey");
    const key = within(dialog).getByLabelText("Web API key");
    await user.type(key, "SECRETKEY123");
    await user.type(within(dialog).getByLabelText(/SteamID/), "76561198000000000");
    await user.click(within(dialog).getByRole("button", { name: "Connect Steam" }));
    expect(setSteamCredentials).toHaveBeenCalledWith("SECRETKEY123", "76561198000000000");
    expect(await within(dialog).findByText(/•••• 1234/)).toBeInTheDocument();
    expect((key as HTMLInputElement).value).toBe("");
    expect(document.body.textContent).not.toContain("SECRETKEY123");
    await waitFor(() => expect(syncStore).toHaveBeenCalledWith("steam"));
  });

  it("Change key on the connected Steam row reuses the dialog, prefills the SteamID and shows only the mask", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("settings", steamExpanded());
    const set = vi.spyOn(api, "setSteamCredentials");
    const row = (await screen.findByText("Steam", { selector: ".st-row-label" })).closest<HTMLElement>(".st-row")!;
    await user.click(within(row).getByRole("button", { name: "Change key" }));
    const dialog = await screen.findByRole("dialog", { name: "Change Steam key" });
    expect(within(dialog).getByLabelText(/SteamID/)).toHaveValue("76561198000000000");
    expect(within(dialog).getByText(/•••• 1234/)).toBeInTheDocument();
    expect(within(dialog).getByLabelText("Web API key")).toHaveValue("");
    await user.type(within(dialog).getByLabelText("Web API key"), "NEWKEY");
    await user.click(within(dialog).getByRole("button", { name: "Replace key" }));
    expect(set).toHaveBeenCalledWith("NEWKEY", "76561198000000000");
    expect(document.body.textContent).not.toContain("NEWKEY");
  });

  it("Disconnect on Steam shows Rust's toast and the row goes back to Connect", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("settings", steamExpanded());
    const disconnect = vi.spyOn(api, "disconnectStore");
    const row = (await screen.findByText("Steam", { selector: ".st-row-label" })).closest<HTMLElement>(".st-row")!;
    await user.click(within(row).getByRole("button", { name: "Disconnect" }));
    expect(disconnect).not.toHaveBeenCalled();
    await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Disconnect" }));
    expect(disconnect).toHaveBeenCalledWith("steam");
    expect(await screen.findByText(/^Steam disconnected\. Your sessions stay/)).toBeInTheDocument();
    await waitFor(() => {
      const after = screen.getByText("Steam", { selector: ".st-row-label" }).closest<HTMLElement>(".st-row")!;
      expect(within(after).getByRole("button", { name: "Connect" })).toBeInTheDocument();
    });
  });

  const storeRow = async (name: string) => (await screen.findByText(name, { selector: ".st-row-label" })).closest<HTMLElement>(".st-row")!;

  it("itch.io and Xbox are key rows with Connect, and the stores with no API have no button at all", async () => {
    renderApp("settings");
    for (const name of ["itch.io", "Xbox"]) {
      const row = await storeRow(name);
      expect(within(row).getByRole("button", { name: "Connect" })).toBeInTheDocument();
      expect(within(row).getByText(/^Not connected/)).toBeInTheDocument();
    }
    const chips = screen.getByRole("list", { name: "Log by hand" });
    for (const name of ["Battle.net", "Meta Quest"]) expect(within(within(chips).getByText(name).closest("li")!).queryByRole("button")).toBeNull();
  });

  it("the itch.io dialog sends the key once, shows the account and only the mask, and the row becomes connected", async () => {
    const user = userEvent.setup();
    const syncStore = vi.fn(() => new Promise<SyncSummary>(() => undefined));
    const { api } = renderApp("settings", { syncStore });
    const setStoreKey = vi.spyOn(api, "setStoreKey");
    await user.click(within(await storeRow("itch.io")).getByRole("button", { name: "Connect" }));
    const dialog = await screen.findByRole("dialog", { name: "Connect itch.io" });
    expect(within(dialog).getByLabelText("itch.io key page")).toHaveValue("https://itch.io/user/settings/api-keys");
    expect(within(dialog).queryByLabelText(/SteamID/)).toBeNull();
    const key = within(dialog).getByLabelText("itch.io API key");
    await user.type(key, "ITCHSECRET123");
    await user.click(within(dialog).getByRole("button", { name: "Connect itch.io" }));
    expect(setStoreKey).toHaveBeenCalledWith("itch", "ITCHSECRET123");
    expect(await within(dialog).findByText(/itch\.io is connected with key •••• 6789 for mothfan\./)).toBeInTheDocument();
    expect((key as HTMLInputElement).value).toBe("");
    expect(document.body.textContent).not.toContain("ITCHSECRET123");
    await waitFor(() => expect(syncStore).toHaveBeenCalledWith("itch"));
  });

  it("a rejected key shows Rust's sentence in the dialog and nothing connects", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("settings");
    vi.spyOn(api, "setStoreKey").mockRejectedValue(new Error("OpenXBL didn't accept this key. Copy the whole key and paste it again."));
    await user.click(within(await storeRow("Xbox")).getByRole("button", { name: "Connect" }));
    const dialog = await screen.findByRole("dialog", { name: "Connect Xbox" });
    await user.type(within(dialog).getByLabelText("OpenXBL API key"), "WRONGKEY");
    await user.click(within(dialog).getByRole("button", { name: "Connect Xbox" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("OpenXBL didn't accept this key. Copy the whole key and paste it again.");
    expect(within(await storeRow("Xbox")).queryByRole("button", { name: "Disconnect" })).toBeNull();
  });

  it("Change key and Disconnect on a connected Xbox row use the same dialog and Rust's toast", async () => {
    const user = userEvent.setup();
    const base = testApi();
    await base.setStoreKey("xbox", "FIRSTKEY");
    const set = vi.fn(base.setStoreKey);
    renderApp("settings", { getSettingsView: base.getSettingsView, getStoreSetup: base.getStoreSetup, setStoreKey: set, disconnectStore: base.disconnectStore });
    await user.click(await screen.findByTestId("store-compact-xbox"));
    await user.click(within(await storeRow("Xbox")).getByRole("button", { name: "Change key" }));
    const dialog = await screen.findByRole("dialog", { name: "Change Xbox key" });
    expect(within(dialog).getByText(/for MothTag\./)).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText("OpenXBL API key"), "NEWKEY");
    await user.click(within(dialog).getByRole("button", { name: "Replace key" }));
    expect(set).toHaveBeenCalledWith("xbox", "NEWKEY");
    await user.click(within(dialog).getByRole("button", { name: "Done" }));
    await user.click(within(await storeRow("Xbox")).getByRole("button", { name: "Disconnect" }));
    await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Disconnect" }));
    expect(await screen.findByText(/^Xbox disconnected\. Your sessions stay\. Reconnect the same account/)).toBeInTheDocument();
    await waitFor(async () => expect(within(await storeRow("Xbox")).getByRole("button", { name: "Connect" })).toBeInTheDocument());
  });

  it("the paste fallback of Epic's login window opens the code dialog and connects with the pasted code", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("settings", { storeLoginStart: () => Promise.resolve() });
    const connect = vi.spyOn(api, "connectStore");
    const row = (await screen.findByText("Epic", { selector: ".st-row-label" })).closest<HTMLElement>(".st-row")!;
    await user.click(within(row).getByRole("button", { name: "Connect" }));
    await user.click(await screen.findByRole("button", { name: "Trouble signing in? Paste a code instead" }));
    const dialog = await screen.findByRole("dialog", { name: "Connect Epic" });
    await user.type(within(dialog).getByLabelText("Code"), "abc123");
    await user.click(within(dialog).getByRole("button", { name: "Connect" }));
    expect(connect).toHaveBeenCalledWith("epic", "abc123");
  });

  it("delete needs DELETE typed, shows where the backup went and what was left alone", async () => {
    const user = userEvent.setup();
    const result: DeleteResult = { backup_dir: "/data/moth-backup-1", backup_json: "/data/moth-backup-1/a.json", backup_db: "/data/moth-backup-1/b.sqlite3", removed: 9, left_alone: ["notes.txt"], keychain_left: ["sync_key"], prefixes_kept: null, restart_needed: true, done: { message: "Your data is gone. A safety backup is in /data/moth-backup-1.", left_alone_lead: "Moth left these alone because they aren't Moth's:", keychain_left_lead: "Moth could not remove these saved sign-ins from your keychain.", restart_label: "Restart Moth" } };
    const deleteAllData = vi.fn(() => Promise.resolve(result));
    const restartApp = vi.fn(() => Promise.resolve());
    renderApp("settings", { deleteAllData, restartApp });
    await openGroup("Privacy & data");
    await openDetail("What Moth keeps");
    await user.click(await screen.findByRole("button", { name: "Delete…" }));
    const dialog = await screen.findByRole("alertdialog");
    const go = within(dialog).getByRole("button", { name: "Delete everything" });
    expect(go).toBeDisabled();
    await user.type(within(dialog).getByLabelText("Type DELETE to confirm"), "delete");
    expect(go).toBeDisabled();
    await user.clear(within(dialog).getByLabelText("Type DELETE to confirm"));
    await user.type(within(dialog).getByLabelText("Type DELETE to confirm"), "DELETE");
    await user.click(go);
    expect(deleteAllData).toHaveBeenCalledWith("DELETE");
    expect(await within(dialog).findByText(/A safety backup is in \/data\/moth-backup-1/)).toBeInTheDocument();
    expect(within(dialog).getByText("notes.txt")).toBeInTheDocument();
    expect(within(dialog).getByText("sync_key")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Restart Moth" }));
    expect(restartApp).toHaveBeenCalled();
  });

  it("while the delete runs Escape, Ctrl+2, Ctrl+K and Cancel do nothing", async () => {
    const user = userEvent.setup();
    let finish: (r: DeleteResult) => void = () => {};
    const deleteAllData = vi.fn(() => new Promise<DeleteResult>((res) => (finish = res)));
    renderApp("settings", { deleteAllData });
    await openGroup("Privacy & data");
    await openDetail("What Moth keeps");
    await user.click(await screen.findByRole("button", { name: "Delete…" }));
    const dialog = await screen.findByRole("alertdialog");
    await user.type(within(dialog).getByLabelText("Type DELETE to confirm"), "DELETE");
    await user.click(within(dialog).getByRole("button", { name: "Delete everything" }));
    await waitFor(() => expect(deleteAllData).toHaveBeenCalled());
    await user.keyboard("{Control>}2{/Control}");
    await user.keyboard("{Control>}k{/Control}");
    expect(screen.queryByRole("dialog", { name: /search/i })).toBeNull();
    expect(screen.getByRole("heading", { name: "Settings" })).toBeInTheDocument();
    expect(screen.getByRole("alertdialog")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Cancel" })).toBeDisabled();
    await user.keyboard("{Escape}");
    expect(screen.getByRole("alertdialog")).toBeInTheDocument();
    await user.click(dialog.parentElement!);
    expect(screen.getByRole("alertdialog")).toBeInTheDocument();
    finish({ backup_dir: "", backup_json: "", backup_db: "", removed: 0, left_alone: [], keychain_left: [], prefixes_kept: null, restart_needed: true, done: { message: "Gone", left_alone_lead: "", keychain_left_lead: "", restart_label: "Restart Moth" } });
    expect(await within(dialog).findByText("Gone")).toBeInTheDocument();
  });

  it("Download a backup first exports the full backup", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("settings");
    const exportFile = vi.spyOn(api, "exportFile");
    await openGroup("Privacy & data");
    await openDetail("What Moth keeps");
    await user.click(await screen.findByRole("button", { name: "Delete…" }));
    await user.click(await screen.findByRole("button", { name: "Download a backup first" }));
    expect(exportFile).toHaveBeenCalledWith("backup");
  });

  it("import shows the summary with skipped rows", async () => {
    const user = userEvent.setup();
    renderApp("settings");
    await openGroup("Privacy & data");
    await openDetail("Back up, export or import");
    expect(await screen.findByRole("button", { name: "Moth backup (.json)" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "CSV" }));
    const report = await screen.findByRole("status", { name: "Import summary" });
    expect(within(report).getByText(/backloggd\.csv/)).toBeInTheDocument();
    expect(within(report).getByText("Games added")).toBeInTheDocument();
    expect(await screen.findByText("Imported backloggd.csv.")).toBeInTheDocument();
    const skipped = within(report).getByRole("region", { name: "Skipped" });
    expect(within(skipped).getByText("No game name in this row.")).toBeInTheDocument();
    expect(within(skipped).getByText("Line 9")).toBeInTheDocument();
  });

  it("a Playnite file that cannot be read shows the Rust reason with Pick another file", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("settings");
    vi.spyOn(api, "importFile").mockRejectedValue(new Error("This does not look like a Playnite library export: no list of games found."));
    await openGroup("Privacy & data");
    await openDetail("Back up, export or import");
    await user.click(await screen.findByRole("button", { name: "Playnite export (.json)" }));
    const problem = await screen.findByRole("alert", { name: "Import problem" });
    expect(within(problem).getByText(/does not look like a Playnite library export/)).toBeInTheDocument();
    expect(within(problem).getByRole("button", { name: "Pick another file" })).toBeInTheDocument();
  });

  it("Data has a How to export from Playnite panel whose steps come from Rust", async () => {
    const user = userEvent.setup();
    renderApp("settings");
    await openGroup("Privacy & data");
    await openDetail("Back up, export or import");
    const summary = await screen.findByText("How to export from Playnite");
    await user.click(summary);
    expect(await screen.findByText(/Playnite has no export button of its own/)).toBeVisible();
    expect(screen.getByText(/Undo import removes everything the file added/)).toBeVisible();
  });

  it("Data has a How to export from RAWG panel and a RAWG file that cannot be read offers another pick", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("settings");
    await openGroup("Privacy & data");
    await openDetail("Back up, export or import");
    await user.click(await screen.findByText("How to export from RAWG"));
    expect(await screen.findByText(/save the page as beaten\.json/)).toBeVisible();
    const importFile = vi.spyOn(api, "importFile").mockRejectedValue(new Error("This does not look like a RAWG library: no list of games found."));
    await user.click(screen.getByRole("button", { name: "RAWG (.json, .csv)" }));
    expect(importFile).toHaveBeenCalledWith("rawg");
    const problem = await screen.findByRole("alert", { name: "Import problem" });
    expect(within(problem).getByRole("button", { name: "Pick another file" })).toBeInTheDocument();
  });

  it("Bottles reads its own folder first and Pick another file asks for a file", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("settings");
    await openGroup("Privacy & data");
    await openDetail("Back up, export or import");
    const importFile = vi.spyOn(api, "importFile").mockRejectedValue(new Error("Bottles' library.yml could not be read (line 3: a quote that never closes)."));
    await user.click(await screen.findByRole("button", { name: "Bottles" }));
    expect(importFile).toHaveBeenLastCalledWith("bottles");
    const problem = await screen.findByRole("alert", { name: "Import problem" });
    await user.click(within(problem).getByRole("button", { name: "Pick another file" }));
    expect(importFile).toHaveBeenLastCalledWith("bottles", true);
  });

  it("Faugus Launcher has its own button and a panel saying what it brings", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("settings");
    await openGroup("Privacy & data");
    await openDetail("Back up, export or import");
    const importFile = vi.spyOn(api, "importFile");
    await user.click(await screen.findByRole("button", { name: "Faugus Launcher" }));
    expect(importFile).toHaveBeenLastCalledWith("faugus");
    await user.click(screen.getByText("What Faugus Launcher brings"));
    expect(await screen.findByText(/it asks for the file/)).toBeVisible();
  });

  it("the display name saves through Rust", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("settings");
    const setDisplayName = vi.spyOn(api, "setDisplayName");
    await openGroup("Profile");
    await openDetail("Edit");
    const input = await screen.findByLabelText("Display name");
    await user.clear(input);
    await user.type(input, "Moth Fan");
    await user.click(within(input.closest("form")!).getByRole("button", { name: "Save" }));
    expect(setDisplayName).toHaveBeenCalledWith("Moth Fan");
  });
});

describe("Settings profile picture", () => {
  it("chooses a picture, shows it in the preview, then removes it back to the initial", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("settings");
    const choose = vi.spyOn(api, "chooseAvatar");
    const clear = vi.spyOn(api, "clearAvatar");
    await openGroup("Profile");
    await openDetail("Edit");
    const preview = await screen.findByTestId("picture-preview");
    expect(preview.querySelector("img")).toBeNull();
    expect(preview.textContent).toBe("M");
    expect(screen.queryByRole("button", { name: "Remove" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Choose picture…" }));
    await waitFor(() => expect(screen.getByTestId("picture-preview").querySelector("img")).not.toBeNull());
    expect(choose).toHaveBeenCalledOnce();
    expect(screen.getByTestId("picture-preview").querySelector("img")?.getAttribute("alt")).toBe("");
    await user.click(await screen.findByRole("button", { name: "Remove" }));
    await waitFor(() => expect(screen.getByTestId("picture-preview").querySelector("img")).toBeNull());
    expect(clear).toHaveBeenCalledOnce();
    expect(screen.getByTestId("picture-preview").textContent).toBe("M");
  });

  it("says in plain words why a file was refused, and keeps the initial", async () => {
    const user = userEvent.setup();
    renderApp("settings", { chooseAvatar: () => Promise.reject(new Error("That file isn't a PNG, JPEG or WebP picture.")) });
    await openGroup("Profile");
    await openDetail("Edit");
    await user.click(await screen.findByRole("button", { name: "Choose picture…" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("That file isn't a PNG, JPEG or WebP picture.");
    expect(screen.getByTestId("picture-preview").querySelector("img")).toBeNull();
  });

  it("does nothing when the dialog is closed", async () => {
    const user = userEvent.setup();
    renderApp("settings", { chooseAvatar: () => Promise.resolve(null) });
    await openGroup("Profile");
    await openDetail("Edit");
    await user.click(await screen.findByRole("button", { name: "Choose picture…" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Choose picture…" })).toBeEnabled());
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getByTestId("picture-preview").querySelector("img")).toBeNull();
  });
});

describe("Settings store sync", () => {
  const progress = (text: string): SyncProgress => ({ store: "steam", phase: "rarity", done: 31, total: 72, text, chip: "Refreshing…", line: [] });
  const summary = (toast: string, outcome: SyncSummary["outcome"] = "done"): SyncSummary => ({ outcome, store: "steam", toast, notes: ["12 games have private achievements"], failures: [], counts: {} as SyncSummary["counts"] });

  function setup(extra: Partial<ReturnType<typeof testApi>> = {}) {
    let push: (p: SyncProgress) => void = () => undefined;
    let finish: (s: SyncSummary) => void = () => undefined;
    const syncStore = vi.fn(() => new Promise<SyncSummary>((resolve) => (finish = resolve)));
    const cancelSync = vi.fn(() => Promise.resolve(true));
    const onSyncProgress = (cb: (p: SyncProgress) => void) => {
      push = cb;
      return () => undefined;
    };
    renderApp("settings", { ...steamExpanded(), syncStore, cancelSync, onSyncProgress, ...extra });
    return { syncStore, cancelSync, push: (p: SyncProgress) => push(p), finish: (s: SyncSummary) => finish(s) };
  }

  const steamRow = async () => (await screen.findByText("Steam", { selector: ".st-row-label" })).closest<HTMLElement>(".st-row")!;

  it("shows Rust's progress text on the row's line, with Cancel, then the summary toast", async () => {
    const user = userEvent.setup();
    const { syncStore, cancelSync, push, finish } = setup();
    await user.click(within(await steamRow()).getByRole("button", { name: "Refresh Steam" }));
    expect(syncStore).toHaveBeenCalledWith("steam");
    push(progress("Rarity 31 of 72"));
    const row = await steamRow();
    expect(await within(row).findByText("Rarity 31 of 72")).toBeInTheDocument();
    expect(row.querySelector(".st-line")).toHaveAttribute("data-state", "syncing");
    await user.click(within(row).getByRole("button", { name: "Cancel" }));
    expect(cancelSync).toHaveBeenCalledTimes(1);
    finish(summary("Sync stopped. What was fetched is kept.", "cancelled"));
    expect(await screen.findByText(/^Sync stopped\. What was fetched is kept\. · 12 games have private achievements/)).toBeInTheDocument();
    await waitFor(() => expect(within(screen.getByText("Steam", { selector: ".st-row-label" }).closest<HTMLElement>(".st-row")!).queryByText("Refreshing…")).toBeNull());
  });

  it("says why when Cancel fails", async () => {
    const user = userEvent.setup();
    const { push } = setup({ cancelSync: vi.fn(() => Promise.reject(new Error("Nothing is syncing."))) });
    await user.click(within(await steamRow()).getByRole("button", { name: "Refresh Steam" }));
    push(progress("Rarity 31 of 72"));
    await user.click(within(await steamRow()).getByRole("button", { name: "Cancel" }));
    expect(await screen.findByText("Nothing is syncing.")).toBeInTheDocument();
  });

  it("disables the other sync buttons while one runs", async () => {
    const user = userEvent.setup();
    setup();
    await user.click(within(await steamRow()).getByRole("button", { name: "Refresh Steam" }));
    await user.click(await screen.findByTestId("store-compact-gog"));
    expect(await screen.findByRole("button", { name: "Refresh GOG" })).toBeDisabled();
  });

  it("Refresh all stores runs the full refresh and shows Rust's toast, including a refused second run", async () => {
    const user = userEvent.setup();
    const syncLibrary = vi.fn(() => Promise.resolve(summary("A refresh is already running.", "already_running")));
    setup({ syncLibrary });
    await user.click(await screen.findByRole("button", { name: "Refresh all stores" }));
    expect(syncLibrary).toHaveBeenCalledTimes(1);
    expect(await screen.findByText(/^A refresh is already running\./)).toBeInTheDocument();
  });

  const header = async () => {
    await screen.findByText("Refresh Steam", { selector: "button" }).catch(() => undefined);
    await waitFor(() => expect(document.querySelector(".st-sync")).not.toBeNull());
    return within(document.querySelector<HTMLElement>(".st-sync")!);
  };

  it("the Stores status row has Refresh all stores that starts the full sync, shows progress and Cancel, then the summary toast", async () => {
    const user = userEvent.setup();
    const finishAll: { current: (s: SyncSummary) => void } = { current: () => undefined };
    const syncLibrary = vi.fn(() => new Promise<SyncSummary>((resolve) => (finishAll.current = resolve)));
    const { cancelSync, push } = setup({ syncLibrary });
    await user.click((await header()).getByRole("button", { name: "Refresh all stores" }));
    expect(syncLibrary).toHaveBeenCalledTimes(1);
    push(progress("Rarity 31 of 72"));
    const h = await header();
    expect(await h.findByText("Rarity 31 of 72", { selector: ".st-row-sub" })).toBeInTheDocument();
    await user.click(h.getByRole("button", { name: "Cancel" }));
    expect(cancelSync).toHaveBeenCalledTimes(1);
    finishAll.current(summary("Sync stopped. What was fetched is kept.", "cancelled"));
    expect(await screen.findByText(/^Sync stopped\. What was fetched is kept\./)).toBeInTheDocument();
    expect((await header()).getByRole("button", { name: "Refresh all stores" })).toBeInTheDocument();
  });

  it("announces progress to a screen reader and leaves the ending to the toast", async () => {
    const user = userEvent.setup();
    const finishAll: { current: (s: SyncSummary) => void } = { current: () => undefined };
    const syncLibrary = vi.fn(() => new Promise<SyncSummary>((resolve) => (finishAll.current = resolve)));
    const { push } = setup({ syncLibrary });
    await user.click((await header()).getByRole("button", { name: "Refresh all stores" }));
    push(progress("Rarity 31 of 72"));
    await waitFor(() => expect(screen.getByTestId("sync-announce")).toHaveTextContent("Rarity 31 of 72"));
    finishAll.current(summary("Sync stopped. What was fetched is kept.", "cancelled"));
    expect((await screen.findByText(/^Sync stopped/)).closest("[aria-live]")).not.toBeNull();
    await waitFor(() => expect(screen.getByTestId("sync-announce")).toBeEmptyDOMElement());
  });

  it("the command palette offers Refresh all stores from any screen and turns into Cancel refresh while running", async () => {
    const user = userEvent.setup();
    const syncLibrary = vi.fn(() => new Promise<SyncSummary>(() => undefined));
    const { cancelSync } = setup({ syncLibrary });
    await screen.findByRole("button", { name: "Refresh Steam" });
    await user.keyboard("{Control>}k{/Control}");
    await user.keyboard("refresh all");
    await user.click(await within(await screen.findByRole("listbox", { name: "Results" })).findByText("Refresh all stores"));
    expect(syncLibrary).toHaveBeenCalledTimes(1);
    await user.keyboard("{Control>}k{/Control}");
    await user.keyboard("cancel");
    await user.click(await screen.findByText("Cancel refresh"));
    expect(cancelSync).toHaveBeenCalledTimes(1);
  });

  it("Tracking shows the installed-games row and scans on request with Rust's summary", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("settings");
    const scan = vi.spyOn(api, "scanInstalled");
    await openGroup("Recording");
    await openDetail("Installed games and game folders");
    const row = await screen.findByTestId("installed-row");
    expect(within(row).getByText("31 found · scanned 3 min ago")).toBeInTheDocument();
    await user.click(within(row).getByRole("button", { name: "Scan now" }));
    expect(scan).toHaveBeenCalled();
    expect(await screen.findByText("31 installed games found.")).toBeInTheDocument();
  });

  it("game folders are listed, added through Rust's dialog and removed", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("settings");
    const add = vi.spyOn(api, "addGameFolder");
    const remove = vi.spyOn(api, "removeGameFolder");
    await openGroup("Recording");
    await openDetail("Installed games and game folders");
    const row = await screen.findByTestId("game-folders-row");
    expect(within(row).getByText("Games")).toBeInTheDocument();
    await user.click(within(row).getByRole("button", { name: "Add folder…" }));
    expect(add).toHaveBeenCalled();
    expect(await screen.findByText("Added New to your game folders.")).toBeInTheDocument();
    await user.click(within(await screen.findByTestId("game-folders-row")).getByRole("button", { name: "Remove Games" }));
    expect(remove).toHaveBeenCalledWith("/home/mira/Games");
  });
});

describe("Launchers on this computer", () => {
  it("shows a found launcher with its switch and folds away one that isn't found", async () => {
    const user = userEvent.setup();
    renderApp("settings");
    await openDetail("Launchers on this computer");
    const group = await screen.findByRole("group", { name: "Launchers on this computer" });
    expect(within(group).getByText("Found (Flatpak) · 23 games")).toBeInTheDocument();
    expect(within(group).queryByTestId("launcher-lutris")).toBeNull();
    await user.click(within(group).getByRole("switch", { name: "Use Heroic's games" }));
    expect(await screen.findByText("Moth leaves Heroic's games alone. Their sessions stay.")).toBeInTheDocument();
    expect(within(group).getByRole("switch", { name: "Use Heroic's games" })).toHaveAttribute("aria-checked", "false");
    await user.click(within(group).getByRole("button", { name: "Show other launchers" }));
    const lutris = within(group).getByTestId("launcher-lutris");
    expect(within(lutris).getByText("Not found")).toBeInTheDocument();
    expect(within(lutris).queryByRole("switch")).toBeNull();
    await user.click(within(lutris).getByRole("button", { name: "Choose its folder…" }));
    expect(await screen.findByText("Moth reads Lutris from /mnt/games/lutris too.")).toBeInTheDocument();
    expect(within(group).getByTestId("launcher-lutris")).toHaveTextContent("/mnt/games/lutris");
  });
});

describe("Launchers Undo", () => {
  it("toasts when Undo fails and refreshes the shared view when it works", async () => {
    const user = userEvent.setup();
    const undo = vi.fn<MothApi["undo"]>().mockRejectedValueOnce(new Error("Undo expired")).mockResolvedValue(undefined as never);
    const getLaunchers = vi.fn(testApi().getLaunchers);
    renderApp("settings", { undo, getLaunchers });
    await openDetail("Launchers on this computer");
    const group = await screen.findByRole("group", { name: "Launchers on this computer" });
    await user.click(within(group).getByRole("switch", { name: "Use Heroic's games" }));
    await user.click(await screen.findByRole("button", { name: "Undo" }));
    expect(await screen.findByText("Undo expired")).toBeInTheDocument();
    await user.click(within(group).getByRole("switch", { name: "Use Heroic's games" }));
    const before = getLaunchers.mock.calls.length;
    await user.click(await screen.findByRole("button", { name: "Undo" }));
    await waitFor(() => expect(getLaunchers.mock.calls.length).toBeGreaterThan(before));
  });
});

describe("Experimental connectors", () => {
  it("lists every experimental store with its tag; the switch turns them all on", async () => {
    const user = userEvent.setup();
    renderApp("settings");
    const group = await screen.findByRole("group", { name: "Experimental connectors" });
    const on = within(group).getByRole("switch", { name: "Use experimental connectors" });
    expect(on).toHaveAttribute("aria-checked", "false");
    for (const id of ["playstation", "nintendo"]) expect(within(await screen.findByTestId(`experimental-${id}`)).getByText("Unofficial · Experimental")).toBeInTheDocument();
    await user.click(on);
    expect(await screen.findByText(/^Experimental connectors on\./)).toBeInTheDocument();
  });

  it("shows the warning first and won't connect until the person says they understand", async () => {
    const user = userEvent.setup();
    const connect = vi.fn<MothApi["connectExperimental"]>(() => Promise.resolve({ view: { title: "Experimental connectors", switch_label: "Use experimental connectors", switch_sub: "", on: true, rows: [] }, toast: "PlayStation connected · 42 games." }));
    const { api } = renderApp("settings", { connectExperimental: connect });
    const setExperimental = vi.spyOn(api, "setExperimental");
    await user.click(within(await screen.findByTestId("experimental-playstation")).getByRole("button", { name: "Connect" }));
    expect(setExperimental).toHaveBeenCalledWith(true);
    const dialog = await screen.findByRole("dialog", { name: "Connect PlayStation" });
    const warnings = within(dialog).getByRole("list", { name: "Before you connect" });
    expect(within(warnings).getAllByRole("listitem")[0]).toHaveTextContent(/^Sony doesn't offer this\./);
    expect(warnings.compareDocumentPosition(within(dialog).getByLabelText("Sign-in token (npsso)")) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    await user.type(within(dialog).getByLabelText("Sign-in token (npsso)"), "a".repeat(64));
    const button = within(dialog).getByRole("button", { name: "Connect" });
    expect(button).toBeDisabled();
    await user.click(within(dialog).getByRole("checkbox", { name: "I understand this is unofficial and experimental" }));
    await user.click(button);
    expect(connect).toHaveBeenCalledWith("playstation", "a".repeat(64));
    expect(await screen.findByText("PlayStation connected · 42 games.")).toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: "Connect PlayStation" })).toBeNull();
  });

  it("says plainly when a connector stopped working and offers no Sync until an update", async () => {
    const view = {
      title: "Experimental connectors",
      switch_label: "Use experimental connectors",
      switch_sub: "",
      on: true,
      rows: [{ id: "playstation", name: "PlayStation", tag: "Unofficial · Experimental", sub: "42 games · synced 2 days ago", problem: "Can't read the game list from PlayStation. Moth needs an update.", connected: true, off: false, actions: [{ kind: "disconnect" as const, label: "Disconnect" }], line: { state: "turned_off_remote" as const, icon: "pause", tone: "late" as const, text: "Stopped working.", action: null, sync_now: false, why: { button: "Why?", title: "Why did PlayStation stop?", body: "Moth can't read PlayStation anymore and paused it." }, inbox: null } }],
    };
    renderApp("settings", { getExperimental: () => Promise.resolve(view) });
    const row = await screen.findByTestId("experimental-playstation");
    expect(within(row).getByRole("status")).toHaveTextContent("Stopped working.");
    await userEvent.setup().click(within(row).getByRole("button", { name: "Why?" }));
    expect(within(row).getByRole("note")).toHaveTextContent("Why did PlayStation stop?");
    expect(within(row).queryByRole("button", { name: "Sync now" })).toBeNull();
    expect(within(row).getByRole("button", { name: "Disconnect" })).toBeInTheDocument();
  });
});

describe("Experimental connectors: one call per row", () => {
  it("a running call disables only its own row and a second click does not repeat it", async () => {
    const line = { state: "connected" as const, icon: "check", tone: "plain" as const, text: "ok", action: null, sync_now: false, why: null, inbox: null };
    const row = (id: string, name: string) => ({ id, name, tag: "Unofficial · Experimental", sub: "", problem: null, connected: true, off: false, actions: [{ kind: "disconnect" as const, label: `Disconnect ${name}` }], line });
    const view = { title: "Experimental connectors", switch_label: "Use experimental connectors", switch_sub: "", on: true, rows: [row("playstation", "PlayStation"), row("nintendo", "Nintendo")] };
    const disconnect = vi.fn<MothApi["disconnectExperimental"]>(() => new Promise(() => {}));
    renderApp("settings", { getExperimental: () => Promise.resolve(view), disconnectExperimental: disconnect });
    const user = userEvent.setup();
    await user.click(await screen.findByTestId("store-compact-playstation"));
    const a = await screen.findByRole("button", { name: "Disconnect PlayStation" });
    await user.click(a);
    await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Disconnect" }));
    await user.click(a);
    expect(disconnect).toHaveBeenCalledTimes(1);
    expect(a).toBeDisabled();
    await user.click(document.querySelector<HTMLButtonElement>(".st-detail-back")!);
    await user.click(await screen.findByTestId("store-compact-nintendo"));
    const b = await screen.findByRole("button", { name: "Disconnect Nintendo" });
    expect(b).toBeEnabled();
    await user.click(b);
    await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Disconnect" }));
    expect(disconnect).toHaveBeenCalledTimes(2);
    expect(disconnect).toHaveBeenLastCalledWith("nintendo");
  });
});

describe("Emulated games", () => {
  it("lists folders per system, says which emulator starts each, and adds a folder", async () => {
    const user = userEvent.setup();
    renderApp("settings");
    await openGroup("Recording");
    await openDetail("Emulated games");
    const rows = await screen.findByTestId("emu-rows");
    expect(within(rows).getByText("SNES · 42 games")).toBeInTheDocument();
    expect(within(rows).getByText("SNES: Starts in RetroArch (snes9x).")).toBeInTheDocument();
    await user.selectOptions(within(rows).getByRole("combobox", { name: "System" }), "ps1");
    await user.click(within(rows).getByRole("button", { name: "Add a folder…" }));
    expect(await screen.findByText("42 emulated games found in 2 folders.")).toBeInTheDocument();
    expect(within(rows).getByText("PlayStation · 42 games")).toBeInTheDocument();
  });
});

describe("a request for a tab or section while Settings is already open", () => {
  async function openProblem(user: ReturnType<typeof userEvent.setup>, title: string, action: string) {
    await openGroup("Help & about");
    await user.click(await screen.findByRole("button", { name: new RegExp(title) }));
    await user.click(await screen.findByRole("button", { name: action }));
  }

  it("Reconnect lands on Stores", async () => {
    const user = userEvent.setup();
    renderApp("settings");
    await openProblem(user, "Epic sign-in expired", "Reconnect");
    await within(await screen.findByRole("navigation", { name: "Settings groups" })).findByRole("button", { name: /^Stores/, current: "page" });
  });

  it.each(["Open sync settings", "Choose folder"])("%s lands on Profile", async (action) => {
    const user = userEvent.setup();
    renderApp("settings");
    await openProblem(user, action === "Choose folder" ? "Sync folder not found" : "Can't reach another device", action);
    await within(await screen.findByRole("navigation", { name: "Settings groups" })).findByRole("button", { name: /^Profile/, current: "page" });
  });

  it("an unconsumed section does not leak to a later visit", async () => {
    const user = userEvent.setup();
    renderApp("settings");
    await openProblem(user, "Epic sign-in expired", "Reconnect");
    await within(await screen.findByRole("navigation", { name: "Settings groups" })).findByRole("button", { name: /^Stores/, current: "page" });
    expect(takeSection()).toBeNull();
  });

  it("go with a tab switches the open screen to it", async () => {
    const user = userEvent.setup();
    function Go() {
      const { go } = useShell();
      return (
        <button type="button" onClick={() => go("settings", { tab: "stores" })}>
          Open stores tab
        </button>
      );
    }
    render(
      <ApiContext.Provider value={testApi()}>
        <ToastProvider>
          <PrefsProvider>
            <DisplayProvider>
              <ShellProvider initialScreen="settings" captureKeys={false}>
                <SyncProvider>
                  <Go />
                  <Settings />
                </SyncProvider>
              </ShellProvider>
            </DisplayProvider>
          </PrefsProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await openGroup("Help & about");
    await user.click(screen.getByRole("button", { name: "Open stores tab" }));
    await within(await screen.findByRole("navigation", { name: "Settings groups" })).findByRole("button", { name: /^Stores/, current: "page" });
  });

  it("go with a tab closes the open Sync screen and shows the tab", async () => {
    const user = userEvent.setup();
    function Go() {
      const { go } = useShell();
      return (
        <button type="button" onClick={() => go("settings", { tab: "about" })}>
          Open about tab
        </button>
      );
    }
    render(
      <ApiContext.Provider value={testApi()}>
        <ToastProvider>
          <PrefsProvider>
            <DisplayProvider>
              <ShellProvider initialScreen="settings" captureKeys={false}>
                <SyncProvider>
                  <Go />
                  <Settings />
                </SyncProvider>
              </ShellProvider>
            </DisplayProvider>
          </PrefsProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await openGroup("Profile");
    await user.click(await screen.findByRole("button", { name: /^Sync: / }));
    await screen.findByRole("heading", { name: "All your devices are up to date" });
    await user.click(screen.getByRole("button", { name: "Open about tab" }));
    await within(await screen.findByRole("navigation", { name: "Settings groups" })).findByRole("button", { name: /^Help & about/, current: "page" });
    expect(screen.queryByRole("heading", { name: "All your devices are up to date" })).toBeNull();
  });
});

describe("Devices after pairing", () => {
  it("closing the pairing flow reloads the device rows", async () => {
    const user = userEvent.setup();
    const base = testApi();
    const getSyncStatus = vi.fn(base.getSyncStatus.bind(base));
    renderApp("settings", { getSyncStatus });
    await openGroup("Profile");
    await waitFor(() => expect(getSyncStatus).toHaveBeenCalled());
    const before = getSyncStatus.mock.calls.length;
    await user.click(await screen.findByRole("button", { name: "Pair a device" }));
    const dialog = await screen.findByRole("dialog");
    await user.keyboard("{Escape}");
    await waitFor(() => expect(dialog).not.toBeInTheDocument());
    await waitFor(() => expect(getSyncStatus.mock.calls.length).toBeGreaterThan(before));
  });
});
