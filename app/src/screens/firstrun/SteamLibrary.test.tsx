import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { startSteamAfter } from "./steamRefresh";
import { MothError } from "../../api/errors";
import type { SteamKeyState } from "../../bindings/SteamKeyState";
import type { SteamLibraryRead } from "../../bindings/SteamLibraryRead";
import type { SyncSummary } from "../../bindings/SyncSummary";
import { DEFAULT_PREFS } from "../../shell/prefs";
import { renderApp, testApi, type Overrides } from "../../testApp";

const DUE = { display: DEFAULT_PREFS, onboarding_done: false, first_run_due: true, language: "en", rtl: false };
const AT_STEAM = { getFirstRunStep: () => Promise.resolve({ step: 11, hours_set: false, finished: false }) };
const KEY = "0123456789ABCDEF0123456789ABCDEF";

function scene(name: string, extra = "") {
  window.history.replaceState(null, "", `/?steamlib=${name}${extra}`);
}

async function open(heading: string | RegExp, overrides: Overrides = {}) {
  const view = renderApp("tonight", { ...AT_STEAM, ...overrides }, DUE);
  const dialog = await screen.findByRole("dialog", { name: "Set up Moth" });
  await within(dialog).findByRole("heading", { name: heading });
  return { ...view, dialog };
}

const FOUND = /^Found your\s*Steam library$/;

const toStores = (dialog: HTMLElement) => within(dialog).findByRole("heading", { name: "Where do you play?" });

beforeEach(() => sessionStorage.clear());
afterEach(() => {
  window.history.replaceState(null, "", "/");
  vi.restoreAllMocks();
});

describe("first run: Steam library (desktop step 3)", () => {
  it("found: the games and hours in the highlight, the account, step 3 of 8, and Continue takes the library in", async () => {
    scene("found");
    const user = userEvent.setup();
    const { dialog, api } = await open(FOUND);
    const accept = vi.spyOn(api, "acceptSteamLibrary");
    expect(dialog.querySelector(".fr-step-of")).toHaveTextContent("Step 3 of 8");
    const figures = [...dialog.querySelectorAll(".sl-fig")].map((f) => f.textContent);
    expect(figures).toEqual(["118games", "1,240hours"]);
    expect(dialog.querySelector(".sl-account")).toHaveTextContent("Mira_88Signed in to Steam on this computer");
    expect(within(dialog).getByText("Read from Steam on this computer. No key and no sign-in needed.")).toBeInTheDocument();
    expect(within(dialog).getByText("Optional: add a Steam key")).toBeInTheDocument();
    expect(dialog.querySelectorAll(".sl-shelf .sl-cv")).toHaveLength(9);
    await user.click(within(dialog).getByRole("button", { name: /^Continue/ }));
    await toStores(dialog);
    expect(accept).toHaveBeenCalledTimes(1);
  });

  it("found: Skip for now adds nothing from Steam and moves on", async () => {
    scene("found");
    const user = userEvent.setup();
    const { dialog, api } = await open(FOUND);
    const accept = vi.spyOn(api, "acceptSteamLibrary");
    const skip = vi.spyOn(api, "skipSteamLibrary");
    await user.click(within(dialog).getByRole("button", { name: "Skip for now" }));
    await toStores(dialog);
    expect(skip).toHaveBeenCalledTimes(1);
    expect(accept).not.toHaveBeenCalled();
  });

  it("several accounts: names and the last sign-in only, the most recent picked, and Use this account takes the chosen one", async () => {
    scene("several");
    const user = userEvent.setup();
    const { dialog, api } = await open("Which Steam account is yours?");
    const pick = vi.spyOn(api, "pickSteamAccount");
    const accept = vi.spyOn(api, "acceptSteamLibrary");
    const list = within(dialog).getByRole("radiogroup", { name: "Steam accounts" });
    const radios = within(list).getAllByRole("radio");
    expect(radios).toHaveLength(3);
    expect(radios[0]).toBeChecked();
    expect(list).toHaveTextContent("Mira_88Signed in today");
    expect(list).toHaveTextContent("dusk.owlSigned in 3 weeks ago");
    expect(list).toHaveTextContent("NikolaSigned in last year");
    expect(list.textContent).not.toMatch(/games|hours|\bh\b/);
    expect(dialog.querySelector(".sl-key")).toBeNull();
    await user.click(within(list).getByText("dusk.owl"));
    await waitFor(() => expect(pick).toHaveBeenCalledWith("76561198000000002"));
    expect(within(dialog).getByRole("heading", { name: "Which Steam account is yours?" })).toBeInTheDocument();
    expect(within(list).getAllByRole("radio")[1]).toBeChecked();
    await user.click(within(dialog).getByRole("button", { name: /^Use this account/ }));
    await toStores(dialog);
    expect(accept).toHaveBeenCalledTimes(1);
  });

  it("several accounts: Continue on the preselected first account still picks before it accepts", async () => {
    scene("several");
    const user = userEvent.setup();
    const { dialog, api } = await open("Which Steam account is yours?");
    const order: string[] = [];
    const pick = vi.spyOn(api, "pickSteamAccount").mockImplementation((id) => {
      order.push(`pick:${id}`);
      return api.getSteamLibrary();
    });
    vi.spyOn(api, "acceptSteamLibrary").mockImplementation(() => {
      order.push("accept");
      return api.getSteamLibrary();
    });
    await user.click(within(dialog).getByRole("button", { name: /^Use this account/ }));
    await toStores(dialog);
    expect(pick).toHaveBeenCalledTimes(1);
    expect(order).toEqual(["pick:76561198000000001", "accept"]);
  });

  it("several accounts: after the selection changes, the account last picked is the one accepted", async () => {
    scene("several");
    const user = userEvent.setup();
    const { dialog, api } = await open("Which Steam account is yours?");
    const order: string[] = [];
    vi.spyOn(api, "pickSteamAccount").mockImplementation((id) => {
      order.push(`pick:${id}`);
      return api.getSteamLibrary();
    });
    vi.spyOn(api, "acceptSteamLibrary").mockImplementation(() => {
      order.push("accept");
      return api.getSteamLibrary();
    });
    const list = within(dialog).getByRole("radiogroup", { name: "Steam accounts" });
    await user.click(within(list).getByText("dusk.owl"));
    await user.click(within(list).getByText("Nikola"));
    await user.click(within(dialog).getByRole("button", { name: /^Use this account/ }));
    await toStores(dialog);
    expect(order.at(-2)).toBe("pick:76561198000000003");
    expect(order.at(-1)).toBe("accept");
    expect(order.filter((o) => o.startsWith("pick:")).every((o, i, a) => i < a.length - 1 || o === "pick:76561198000000003")).toBe(true);
  });

  it("several accounts: None of these are mine adds nothing", async () => {
    scene("several");
    const user = userEvent.setup();
    const { dialog, api } = await open("Which Steam account is yours?");
    const accept = vi.spyOn(api, "acceptSteamLibrary");
    const skip = vi.spyOn(api, "skipSteamLibrary");
    await user.click(within(dialog).getByRole("button", { name: "None of these are mine" }));
    await toStores(dialog);
    expect(skip).toHaveBeenCalledTimes(1);
    expect(accept).not.toHaveBeenCalled();
  });

  it("the last sign-in reads in days, then weeks, then months, then last year", async () => {
    scene("several");
    const days = [1, 13, 14, 59, 60, 364, 365, 800];
    const { dialog } = await open("Which Steam account is yours?", {
      getSteamLibrary: () =>
        Promise.resolve({
          state: "several_accounts",
          accounts: days.map((d, i) => ({ id: `7656119800000000${i + 1}`, display_name: `acc${i}`, last_signed_in: 0n, days_ago: d })),
          chosen: "76561198000000001",
          games: 118,
          minutes: 74400n,
          installed: 14,
          covers: [],
          folder_custom: false,
          key: { state: "none", owned: null, shared: null },
        }),
    });
    const lines = [...within(dialog).getByRole("radiogroup").querySelectorAll(".sl-acc-text span")].map((s) => s.textContent);
    expect(lines).toEqual([
      "Signed in 1 day ago",
      "Signed in 13 days ago",
      "Signed in 2 weeks ago",
      "Signed in 8 weeks ago",
      "Signed in 2 months ago",
      "Signed in 12 months ago",
      "Signed in last year",
      "Signed in last year",
    ]);
  });

  it("no account: Open Steam, Look again, and Continue without Steam needs nothing typed", async () => {
    scene("no_account");
    const user = userEvent.setup();
    const { dialog, api } = await open("Steam is here, but no one is signed in");
    const openSteam = vi.spyOn(api, "openSteamClient");
    const rescan = vi.spyOn(api, "rescanSteamLibrary");
    expect(within(dialog).getByText("Have a Steam key?")).toBeInTheDocument();
    expect(dialog.querySelector(".sl-shelf[data-dim]")).not.toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "Open Steam" }));
    expect(openSteam).toHaveBeenCalledTimes(1);
    await user.click(within(dialog).getByRole("button", { name: "Look again" }));
    expect(rescan).toHaveBeenCalledTimes(1);
    window.dispatchEvent(new Event("focus"));
    expect(rescan).toHaveBeenCalledTimes(2);
    await user.click(within(dialog).getByRole("button", { name: /^Continue without Steam/ }));
    await toStores(dialog);
  });

  it("nothing: Choose the Steam folder says when the folder holds no library, and Continue moves on", async () => {
    scene("nothing");
    const user = userEvent.setup();
    const { dialog } = await open("No Steam library on this computer");
    await user.click(within(dialog).getByRole("button", { name: "Choose the Steam folder" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("That folder doesn't hold a Steam library.");
    await user.click(within(dialog).getByRole("button", { name: /^Continue/ }));
    await toStores(dialog);
  });

  it("nothing: a folder that holds Steam shows the library it found", async () => {
    scene("nothing", "&steamfolder=ok");
    const user = userEvent.setup();
    const { dialog } = await open("No Steam library on this computer");
    await user.click(within(dialog).getByRole("button", { name: "Choose the Steam folder" }));
    await within(dialog).findByRole("heading", { name: FOUND });
  });

  it("installed only: the installed count, the stronger key offer, and Continue adds nothing it cannot", async () => {
    scene("installed_only");
    const user = userEvent.setup();
    const { dialog, api } = await open(/^Found your installed\s*Steam games$/);
    const accept = vi.spyOn(api, "acceptSteamLibrary");
    expect([...dialog.querySelectorAll(".sl-fig")].map((f) => f.textContent)).toEqual(["14installed games"]);
    expect(within(dialog).getByText("Adds every game you own with its hours, and tags the ones family shares with you.")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: /^Continue/ }));
    await toStores(dialog);
    expect(accept).not.toHaveBeenCalled();
  });

  it("the key is tested as it lands, with the chosen account's SteamID, and the box counts only after the Steam refresh it starts", async () => {
    scene("found");
    const user = userEvent.setup();
    const { dialog, api } = await open(FOUND);
    const save = vi.spyOn(api, "setSteamCredentials");
    const refresh = api.syncStore.bind(api);
    let finish: () => void = () => undefined;
    const gate = new Promise<void>((resolve) => (finish = resolve));
    const sync = vi.spyOn(api, "syncStore").mockImplementation((store) => gate.then(() => refresh(store)));
    await user.click(within(dialog).getByRole("button", { name: "Add a key" }));
    expect(within(dialog).getByLabelText("Steam key")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Not now" }));
    expect(within(dialog).queryByLabelText("Steam key")).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "Add a key" }));
    await user.type(within(dialog).getByLabelText("Steam key"), KEY);
    await waitFor(() => expect(save).toHaveBeenCalledWith(KEY, "76561198000000001"));
    await waitFor(() => expect(sync).toHaveBeenCalledWith("steam"));
    const reading = await within(dialog).findByRole("status");
    expect(reading).toHaveTextContent("Key addedReading your Steam library…");
    expect(dialog.textContent).not.toMatch(/of these games/);
    finish();
    await waitFor(() => expect(within(dialog).getByRole("status")).toHaveTextContent("112 of these games are yours. 6 are shared with you by family. Shared games get a small Shared tag."));
    expect(within(dialog).getByRole("status")).toHaveTextContent("Key added");
  });

  it("only an invalid key reads as refused: an offline or unsaved key toasts its own reason and keeps the field", async () => {
    scene("found");
    const user = userEvent.setup();
    const offline = new MothError({ code: "network", message: "Can't reach Steam. Try again when you're online." });
    const { dialog } = await open(FOUND, { setSteamCredentials: () => Promise.reject(offline) });
    await user.click(within(dialog).getByRole("button", { name: "Add a key" }));
    await user.type(within(dialog).getByLabelText("Steam key"), KEY);
    expect(await screen.findByText("Can't reach Steam. Try again when you're online.")).toBeInTheDocument();
    expect(within(dialog).queryByText(/Steam refused this key/)).toBeNull();
    expect(dialog.querySelector(".sl-key")).toHaveAttribute("data-state", "field");
    expect(within(dialog).getByLabelText("Steam key")).toBeInTheDocument();
  });

  it("a refused key keeps the field open with the reason", async () => {
    scene("key_refused");
    const user = userEvent.setup();
    const { dialog } = await open(FOUND);
    await user.click(within(dialog).getByRole("button", { name: "Add a key" }));
    await user.type(within(dialog).getByLabelText("Steam key"), KEY);
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("Steam refused this key. Copy it again from your Steam key page: it has 32 letters and numbers.");
    expect(dialog.querySelector(".sl-key")).toHaveAttribute("data-state", "refused");
    expect(within(dialog).getByRole("button", { name: "Open the Steam key page" })).toBeInTheDocument();
  });

  it("keyed: the key box reads Key added with Change key", async () => {
    scene("keyed");
    const { dialog } = await open(FOUND);
    expect(within(dialog).getByRole("status")).toHaveTextContent("Key added112 of these games are yours. 6 are shared with you by family.");
    expect(within(dialog).getByRole("button", { name: "Change key" })).toBeInTheDocument();
  });

  it("private details: the warning with the privacy settings and Try again, once Rust sends the state", async () => {
    scene("private");
    const user = userEvent.setup();
    const { dialog, api } = await open(FOUND);
    const state: SteamKeyState = (await api.getSteamLibrary()).key.state;
    expect(state).toBe("private");
    const link = vi.spyOn(api, "openLink");
    const box = within(dialog).getByRole("status");
    expect(box).toHaveTextContent("Key saved, but your Steam game details are private");
    await user.click(within(box).getByRole("button", { name: "Open Steam privacy settings" }));
    expect(link).toHaveBeenCalledWith("https://steamcommunity.com/my/edit/settings?snapshot=true");
    expect(within(box).getByRole("button", { name: "Try again" })).toBeInTheDocument();
  });

  it("private details: Try again refreshes Steam and reads again when it ends, without waiting for the window's focus", async () => {
    scene("private");
    const user = userEvent.setup();
    const { dialog, api } = await open(FOUND);
    const fixed: SteamLibraryRead = { ...(await api.getSteamLibrary()), key: { state: "added", owned: 112, shared: 6 } };
    const summary: SyncSummary = await api.syncStore("steam");
    let finish: () => void = () => undefined;
    const sync = vi.spyOn(api, "syncStore").mockImplementation(() => new Promise((resolve) => (finish = () => resolve(summary))));
    const read = vi.spyOn(api, "getSteamLibrary").mockResolvedValue(fixed);
    await user.click(within(within(dialog).getByRole("status")).getByRole("button", { name: "Try again" }));
    expect(sync).toHaveBeenCalledWith("steam");
    expect(read).not.toHaveBeenCalled();
    finish();
    await waitFor(() => expect(within(dialog).getByRole("status")).toHaveTextContent("Key added112 of these games are yours."));
  });

  it("Back returns to Profile", async () => {
    scene("found");
    const user = userEvent.setup();
    const { dialog } = await open(FOUND);
    await user.click(within(dialog).getByRole("button", { name: "Back" }));
    await within(dialog).findByRole("heading", { name: "Set up your profile" });
  });

  it("first run completes with every step skipped and nothing typed", async () => {
    scene("nothing", "&firstrun=no_stores");
    const user = userEvent.setup();
    const { dialog, api } = await open(/what you play/, { getFirstRunStep: () => Promise.resolve({ step: 0, hours_set: false, finished: false }) });
    const finish = vi.spyOn(api, "finishFirstRun");
    await user.click(within(dialog).getByRole("button", { name: /^Import my games/ }));
    await within(dialog).findByRole("heading", { name: "Set up your profile" });
    await user.click(within(dialog).getByRole("button", { name: "Skip for now" }));
    await within(dialog).findByRole("heading", { name: "No Steam library on this computer" });
    await user.click(within(dialog).getByRole("button", { name: /^Continue/ }));
    await toStores(dialog);
    await user.click(within(dialog).getByRole("button", { name: "Skip for now" }));
    await within(dialog).findByRole("heading", { name: "Hours a week" });
    await user.click(within(dialog).getByRole("button", { name: /^Continue/ }));
    await within(dialog).findByRole("heading", { name: "Moth starts from today" });
    await user.click(within(dialog).getByRole("button", { name: "Look around first" }));
    await waitFor(() => expect(finish).toHaveBeenCalled());
  });
});

describe("first run on a phone", () => {
  it("a narrow desktop window keeps the desktop flow with the Steam library step", async () => {
    const width = window.innerWidth;
    Object.defineProperty(window, "innerWidth", { configurable: true, value: 400 });
    try {
      const user = userEvent.setup();
      renderApp("tonight", { getFirstRunStep: () => Promise.resolve({ step: 8, hours_set: false, finished: false }), getPlatformHints: () => Promise.resolve({ deck: false, game_mode: false, on_battery: null, phone: false }) }, DUE);
      const dialog = await screen.findByRole("dialog", { name: "Set up Moth" });
      await within(dialog).findByRole("heading", { name: "Set up your profile" });
      expect(dialog.querySelector(".fr-step-of")).toHaveTextContent("Step 2 of 8");
      await user.click(within(dialog).getByRole("button", { name: "Skip for now" }));
      await within(dialog).findByRole("heading", { name: FOUND });
    } finally {
      Object.defineProperty(window, "innerWidth", { configurable: true, value: width });
    }
  });

  it("has no Steam library step: Profile is the last of the four phone steps, and Steam's files are never read", async () => {
    const width = window.innerWidth;
    Object.defineProperty(window, "innerWidth", { configurable: true, value: 400 });
    window.history.replaceState(null, "", "/?platform=android");
    try {
      const read = vi.fn(() => Promise.reject(new Error("a phone never reads Steam's files")));
      renderApp("tonight", { getSteamLibrary: read, getFirstRunStep: () => Promise.resolve({ step: 8, hours_set: false, finished: false }), getPlatformHints: () => Promise.resolve({ deck: false, game_mode: false, on_battery: null, phone: true }) }, DUE);
      const dialog = await screen.findByRole("dialog", { name: "Set up Moth" });
      await within(dialog).findByRole("heading", { name: "Set up your profile" });
      expect(dialog.querySelector(".fr-step-of")).toHaveTextContent("Step 4 of 4");
      expect(read).not.toHaveBeenCalled();
    } finally {
      Object.defineProperty(window, "innerWidth", { configurable: true, value: width });
    }
  });

  it("a stored Steam library step (11) resumes on Where do you play?", async () => {
    window.history.replaceState(null, "", "/?platform=android");
    renderApp("tonight", AT_STEAM, DUE);
    const dialog = await screen.findByRole("dialog", { name: "Set up Moth" });
    await toStores(dialog);
  });
});

describe("startSteamAfter: a saved key always gets a Steam refresh of its own", () => {
  it("starts Steam at once when nothing runs", () => {
    const calls: string[] = [];
    const sync = { scope: null, start: (s: string, onEnd?: () => void) => (calls.push(s), onEnd?.()) };
    const after = vi.fn();
    startSteamAfter(sync as never, after);
    expect(calls).toEqual(["steam"]);
    expect(after).toHaveBeenCalledTimes(1);
  });

  it("waits for a running sync, even a Steam one, then starts Steam's own", () => {
    for (const running of ["gog", "steam", "all"]) {
      const calls: string[] = [];
      const ends: (() => void)[] = [];
      const sync = { scope: running, start: (s: string, onEnd?: () => void) => (calls.push(s), onEnd && ends.push(onEnd)) };
      const after = vi.fn();
      startSteamAfter(sync as never, after);
      expect(calls, running).toEqual([running]);
      expect(after).not.toHaveBeenCalled();
      ends.shift()!();
      expect(calls, running).toEqual([running, "steam"]);
      ends.shift()!();
      expect(after).toHaveBeenCalledTimes(1);
    }
  });
});

describe("a headline whose translation has no line break", () => {
  it("is one line, with no empty first line", async () => {
    scene("found");
    const base = testApi();
    const copy = await base.getFirstRunCopy();
    const flat = { ...copy, steam_library: { ...copy.steam_library, found_top: "", found_lit: "Found your Steam library" } };
    const { dialog } = await open(FOUND, { getFirstRunCopy: () => Promise.resolve(flat) });
    const heading = within(dialog).getByRole("heading", { name: FOUND });
    expect(heading.querySelector("br")).toBeNull();
    expect(heading.textContent).toBe("Found your Steam library");
  });
});

describe("more than one Steam account on this computer", () => {
  const NOTE = "Without a Steam key, only games you have played on this computer are listed, so the list may be incomplete.";

  it("says the list may be incomplete while choosing an account", async () => {
    scene("several");
    const { dialog } = await open("Which Steam account is yours?");
    expect(within(dialog).getByText(NOTE)).toBeInTheDocument();
  });

  it("says the list may be incomplete on found when multiple accounts exist and no key is added, and hides it with a key or one account", async () => {
    const accounts = [
      { id: "76561198000000001", display_name: "Mira_88", last_signed_in: 0n, days_ago: 0 },
      { id: "76561198000000002", display_name: "dusk.owl", last_signed_in: 0n, days_ago: 20 },
    ];
    const base: SteamLibraryRead = {
      state: "found",
      accounts,
      chosen: "76561198000000001",
      games: 12,
      minutes: 600n,
      installed: 4,
      covers: [],
      folder_custom: false,
      key: { state: "none", owned: null, shared: null },
    };
    const first = await open(FOUND, { getSteamLibrary: () => Promise.resolve(base) });
    expect(within(first.dialog).getByText(NOTE)).toBeInTheDocument();
    first.unmount();

    const withKey = await open(FOUND, {
      getSteamLibrary: () => Promise.resolve({ ...base, key: { state: "added", owned: 50, shared: 0 } }),
    });
    expect(within(withKey.dialog).queryByText(NOTE)).toBeNull();
    withKey.unmount();

    const single = await open(FOUND, {
      getSteamLibrary: () => Promise.resolve({ ...base, accounts: [accounts[0]!] }),
    });
    expect(within(single.dialog).queryByText(NOTE)).toBeNull();
  });
});
