import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fixtureApi } from "../../api/fixture";
import { ApiContext } from "../../api/context";
import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import type { FirstRunView } from "../../bindings/FirstRunView";
import type { PhoneFoundView } from "../../bindings/PhoneFoundView";
import deShared from "../../api/fixtures/i18n/de/first_run-shared.json";
import deSynced from "../../api/fixtures/i18n/de/first_run-phone_synced.json";
import phonePaired from "../../api/fixtures/first_run/phone_paired.json";
import usual from "../../api/fixtures/first_run/usual.json";
import { DEFAULT_PREFS } from "../../shell/prefs";
import { renderApp, type Overrides } from "../../testApp";
import { Sync } from "./Sync";
import { firstRunPrompts } from "../../pad/prompts";

vi.mock("../../pad/prompts", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../../pad/prompts")>();
  return { ...actual, firstRunPrompts: vi.fn(actual.firstRunPrompts) };
});

const DUE = { display: DEFAULT_PREFS, onboarding_done: false, first_run_due: true, language: "en", rtl: false };
const PHONE = { getPlatformHints: () => Promise.resolve({ deck: false, game_mode: false, on_battery: null, phone: true }) };
const wide = window.innerWidth;

beforeEach(() => {
  Object.defineProperty(window, "innerWidth", { configurable: true, value: 412 });
});

afterEach(() => {
  Object.defineProperty(window, "innerWidth", { configurable: true, value: wide });
  vi.unstubAllGlobals();
  sessionStorage.clear();
});

async function open(overrides: Overrides = {}, scene?: string) {
  if (scene) vi.stubGlobal("location", { ...window.location, search: `?firstrun=${scene}` });
  const view = renderApp("tonight", { ...PHONE, ...overrides } as Overrides, DUE);
  const dialog = await screen.findByRole("dialog", { name: "Set up Moth" });
  await within(dialog).findAllByRole("heading");
  return { ...view, dialog };
}

const heading = (dialog: HTMLElement, name: string) => within(dialog).findByRole("heading", { level: 1, name });
const found = (over: Partial<PhoneFoundView>): PhoneFoundView => ({ available: true, usage_access: true, count: 0, count_label: "", apps: [], dismissed: [], ...over });

describe("phone first run: four steps", () => {
  it("opens on Sync, step 1 of 4, with every way to pair and no device chips", async () => {
    const { dialog } = await open();
    await heading(dialog, "Sync with your other device");
    expect(within(dialog).getByText("Step 1 of 4")).toBeInTheDocument();
    for (const name of ["Scan its code", "Enter the code", "Show a code here", "I don't have Moth on another device"]) expect(within(dialog).getByRole("button", { name })).toBeInTheDocument();
    expect(within(dialog).getByText("Settings → Devices → Pair a device").tagName).toBe("STRONG");
    expect(dialog.querySelector(".pf-kinds")).toBeNull();
    expect(within(dialog).queryByRole("button", { name: "Back" })).toBeNull();
  });

  it("Sync is the first step, so the pad offers no Back there either", async () => {
    vi.mocked(firstRunPrompts).mockClear();
    await open();
    await waitFor(() => expect(vi.mocked(firstRunPrompts)).toHaveBeenCalledWith("sync", expect.anything()));
    const onSync = vi.mocked(firstRunPrompts).mock.calls.filter(([step]) => step === "sync");
    expect(onSync.every(([, can]) => !can.back)).toBe(true);
  });

  it("skipping all four finishes first run with no picks and leaves the hours to Rust, never the view's default 8", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open();
    const finish = vi.spyOn(api, "finishFirstRun");
    await user.click(await within(dialog).findByRole("button", { name: "I don't have Moth on another device" }));
    await heading(dialog, "Let Moth see which games you open");
    expect(within(dialog).getByText("Step 2 of 4")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Skip for now" }));
    await heading(dialog, "Connect your stores");
    expect(within(dialog).getByText("Step 3 of 4")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Skip for now" }));
    await heading(dialog, "Set up your profile");
    expect(within(dialog).getByText("Step 4 of 4")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Finish" })).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Skip for now" }));
    await waitFor(() => expect(finish).toHaveBeenCalledWith([], false, null, null));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Set up Moth" })).not.toBeInTheDocument());
  });

  it("Show a code here waits with the code inline; going on alone cancels the pairing", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open();
    const cancel = vi.spyOn(api, "pairingAct");
    await user.click(await within(dialog).findByRole("button", { name: "Show a code here" }));
    await heading(dialog, "Scan this on your other device");
    expect(await within(dialog).findByText("Waiting for your other device")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Scan its code instead" })).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "I don't have Moth on another device" }));
    await heading(dialog, "Let Moth see which games you open");
    expect(cancel).toHaveBeenCalledWith("cancel");
  });

  it("Scan its code instead cancels the shown code before the sheet opens its own session", async () => {
    const user = userEvent.setup();
    let release: () => void = () => {};
    const calls: string[] = [];
    const { dialog, api } = await open({
      pairingAct: (action) => {
        calls.push(`act:${action}`);
        return new Promise((resolve) => (release = () => resolve(null)));
      },
    });
    const opened = vi.spyOn(api, "pairingOpen");
    vi.spyOn(api, "scanPairingCode").mockReturnValue(new Promise(() => {}));
    await user.click(await within(dialog).findByRole("button", { name: "Show a code here" }));
    await within(dialog).findByText("Waiting for your other device");
    await user.click(within(dialog).getByRole("button", { name: "Scan its code instead" }));
    expect(calls).toEqual(["act:cancel"]);
    expect(opened).not.toHaveBeenCalledWith("choose");
    await act(async () => release());
    await waitFor(() => expect(opened).toHaveBeenCalledWith("choose"));
    expect(calls).toEqual(["act:cancel"]);
  });

  it("pairing from step 1 does not end setup: Done shows the paired state and Continue reaches phone games", async () => {
    const user = userEvent.setup();
    vi.stubGlobal("location", { ...window.location, search: "?scene=pair-paired" });
    let paired = false;
    const { dialog, api } = await open({
      getFirstRunView: () => Promise.resolve(structuredClone((paired ? phonePaired : usual) as unknown as FirstRunView)),
      pairingAct: (action) => {
        if (action === "done") paired = true;
        return Promise.resolve(null);
      },
    });
    const skip = vi.spyOn(api, "skipFirstRun");
    await user.click(await within(dialog).findByRole("button", { name: "Show a code here" }));
    await user.click(await screen.findByRole("button", { name: "Done" }));
    await heading(dialog, "Paired with Mira's PC");
    await user.click(within(dialog).getByRole("button", { name: /^Continue/ }));
    await heading(dialog, "Let Moth see which games you open");
    expect(skip).not.toHaveBeenCalled();
  });

  it("Scan its code opens the pairing sheet on the camera, Enter the code on the typed code", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open();
    const scan = vi.spyOn(api, "scanPairingCode").mockReturnValue(new Promise(() => {}));
    await user.click(await within(dialog).findByRole("button", { name: "Scan its code" }));
    await waitFor(() => expect(scan).toHaveBeenCalledTimes(1));
    expect(await screen.findByTestId("pair-camera")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Close" }));
    await user.click(await within(dialog).findByRole("button", { name: "Enter the code" }));
    expect(await screen.findByRole("textbox", { name: "Enter the code" })).toBeInTheDocument();
  });
});

describe("phone first run: phone games", () => {
  it("asks, then after Settings lists the games with the match line and counts the ticked ones", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open({}, "usual");
    const add = vi.spyOn(api, "addPhoneGames");
    await user.click(await within(dialog).findByRole("button", { name: "I don't have Moth on another device" }));
    await heading(dialog, "Let Moth see which games you open");
    expect(within(dialog).getByText("Come back here")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Open settings" }));
    await act(async () => document.dispatchEvent(new Event("visibilitychange")));
    await heading(dialog, "These look like games");
    expect(within(dialog).getByText("Same as Hollow Knight in your library")).toBeInTheDocument();
    expect(within(dialog).queryByText("Maps")).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "Count 2 games" }));
    await heading(dialog, "Connect your stores");
    expect(add).toHaveBeenCalledWith([
      { package: "com.example.hollow", label: "Hollow Knight", choice: { kind: "same_game", appid: "local:hollow" } },
      { package: "com.example.new", label: "Brand New", choice: { kind: "new_game" } },
    ]);
  });

  it("back without access shows the denied state, where Log by hand goes on", async () => {
    const user = userEvent.setup();
    const { dialog } = await open({ getPhoneFound: () => Promise.resolve(found({ usage_access: false })), openUsageSettings: () => Promise.resolve() });
    await user.click(await within(dialog).findByRole("button", { name: "I don't have Moth on another device" }));
    await user.click(await within(dialog).findByRole("button", { name: "Open settings" }));
    await act(async () => document.dispatchEvent(new Event("visibilitychange")));
    await heading(dialog, "Moth can't see your phone games yet");
    expect(within(dialog).getByText("Usage access is off for Moth")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Open settings again" })).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Log by hand" }));
    await heading(dialog, "Connect your stores");
  });

  it("with access and no games it says so, and Back returns to Sync", async () => {
    const user = userEvent.setup();
    const { dialog } = await open({ getPhoneFound: () => Promise.resolve(found({})) });
    await user.click(await within(dialog).findByRole("button", { name: "I don't have Moth on another device" }));
    await heading(dialog, "No games on this phone yet");
    expect(within(dialog).getByText("Usage access is on")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Back" }));
    await heading(dialog, "Sync with your other device");
  });
});

describe("phone first run: stores and profile", () => {
  it("alone: stores and consoles as rows, one Experimental note, the price key, no pair tile", async () => {
    const { dialog } = await open({ getFirstRunStep: () => Promise.resolve({ step: 1, hours_set: false, finished: false }) }, "no_stores");
    await heading(dialog, "Connect your stores");
    expect(within(dialog).getByText("Consoles")).toBeInTheDocument();
    expect(dialog.querySelectorAll(".pf-store")).toHaveLength(7);
    expect(within(dialog).getAllByText("Experimental: unofficial, it may stop working when the service changes.")).toHaveLength(1);
    expect(within(within(dialog).getByRole("region", { name: "Optional" })).getByText("Prices")).toBeInTheDocument();
    expect(dialog.querySelector('[data-store="pair"]')).toBeNull();
  });

  it("paired: what came over by sync, stores to connect on the PC, consoles still on the phone", async () => {
    const { dialog } = await open({ getFirstRunStep: () => Promise.resolve({ step: 1, hours_set: false, finished: false }) }, "phone_synced");
    await heading(dialog, "Your stores");
    expect(within(dialog).getByText("Synced from Mira's PC")).toBeInTheDocument();
    expect(within(dialog).getByText("Connected on Mira's PC")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Sign in here" })).toBeInTheDocument();
    const missing = within(dialog).getByRole("region", { name: "Not connected yet" });
    expect(within(missing).getAllByText("Connect it on Mira's PC")).toHaveLength(1);
    expect(within(missing).getAllByRole("button", { name: "Connect" })).toHaveLength(2);
    expect(within(missing).getByText("Prices")).toBeInTheDocument();
  });

  it("paired Profile says where the name came from and Finish sends no hours, so the synced ones stand", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open({ getFirstRunStep: () => Promise.resolve({ step: 8, hours_set: false, finished: false }) }, "phone_synced");
    const finish = vi.spyOn(api, "finishFirstRun");
    await heading(dialog, "Your profile");
    expect(within(dialog).getByText(/came over from Mira's PC/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Back" }));
    await heading(dialog, "Your stores");
    await user.click(within(dialog).getByRole("button", { name: /^Continue/ }));
    await user.click(await within(dialog).findByRole("button", { name: "Finish" }));
    await waitFor(() => expect(finish).toHaveBeenCalledWith([], false, null, null));
  });
});

describe("phone first run: the paired Sync step", () => {
  it.each([
    ["phone_paired", "Paired with Mira's PC", "Syncing with Mira's PC"],
    ["phone_syncing", "Syncing with Mira's PC", "games found"],
    ["phone_synced", "Your library is here", "Synced with Mira's PC just now"],
  ])("%s", async (scene, title, line) => {
    const user = userEvent.setup();
    const { dialog } = await open({}, scene);
    await heading(dialog, title);
    expect(within(dialog).getAllByText(line).length).toBeGreaterThan(0);
    await user.click(within(dialog).getByRole("button", { name: /^Continue/ }));
    await heading(dialog, "Let Moth see which games you open");
  });
});

describe("phone first run in German", () => {
  it("shows the translated Sync step and dots", () => {
    const copy = deShared as unknown as FirstRunCopy;
    render(
      <ApiContext.Provider value={fixtureApi()}>
        <Sync copy={copy} view={{ ...(deSynced as unknown as FirstRunView), paired: null }} onNext={() => {}} onPaired={() => {}} />
      </ApiContext.Provider>,
    );
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Mit deinem anderen Gerät synchronisieren");
    expect(screen.getByText("Schritt 1 von 4")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Seinen Code scannen" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Ich habe Moth auf keinem anderen Gerät" })).toBeInTheDocument();
  });

  it("shows the translated paired block", () => {
    const view = deSynced as unknown as FirstRunView;
    render(
      <ApiContext.Provider value={fixtureApi()}>
        <Sync copy={deShared as unknown as FirstRunCopy} view={view} onNext={() => {}} onPaired={() => {}} />
      </ApiContext.Provider>,
    );
    expect(view.paired?.stores_title).toBe("Deine Stores");
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(view.paired?.title ?? "");
    expect(view.paired?.connect_there).toBe("Auf Mira's PC verbinden");
  });
});
