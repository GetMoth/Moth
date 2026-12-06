import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { DEFAULT_PREFS } from "../../shell/prefs";
import { fixtureApi } from "../../api/fixture";
import { renderApp, type Overrides } from "../../testApp";

const DUE = { display: DEFAULT_PREFS, onboarding_done: false, first_run_due: true, language: "en", rtl: false };

afterEach(() => {
  document.documentElement.removeAttribute("data-motion");
});

async function open(overrides: Overrides = {}, prefs = DUE) {
  const view = renderApp("tonight", overrides, prefs);
  const dialog = await screen.findByRole("dialog", { name: "Set up Moth" });
  await within(dialog).findAllByRole("heading");
  return { ...view, dialog };
}

describe("first run: gating", () => {
  it("is not shown when first run is not due, and Replay setup brings it back at Hello", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("settings", {}, { ...DUE, first_run_due: false, onboarding_done: true });
    const replay = vi.spyOn(api, "replaySetup");
    expect(screen.queryByRole("dialog", { name: "Set up Moth" })).not.toBeInTheDocument();
    await user.click(await screen.findByRole("button", { name: /^Privacy & data/ }));
    await user.click(await screen.findByRole("button", { name: /^Back up, export or import/ }));
    await user.click(await screen.findByRole("button", { name: "Replay setup" }));
    expect(replay).toHaveBeenCalled();
    const dialog = await screen.findByRole("dialog", { name: "Set up Moth" });
    expect(await within(dialog).findByRole("heading", { level: 1 })).toHaveTextContent("Record");
  });

  it("onboarding_done alone does not decide: first_run_due does", async () => {
    renderApp("tonight", {}, { ...DUE, onboarding_done: true });
    expect(await screen.findByRole("dialog", { name: "Set up Moth" })).toBeInTheDocument();
  });
});

describe("first run: Hello", () => {
  it("takes every word from the API, records the step", async () => {
    const { api, dialog } = await open();
    const copy = await api.getFirstRunCopy();
    expect(within(dialog).getByRole("heading", { level: 1 })).toHaveTextContent(`${copy.hello.headline_top}${copy.hello.headline_lit}`);
    expect(within(dialog).getByText(copy.hello.body)).toBeInTheDocument();
    expect(within(dialog).getByText(copy.hello.local_line)).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: copy.hello.primary })).toHaveFocus();
    expect(within(dialog).getByRole("img", { name: /Moth logo/ })).toBeInTheDocument();
    expect(dialog.querySelector(".fr-host")).toBeNull();
    expect(within(dialog).queryByRole("button", { name: /sign in/i })).not.toBeInTheDocument();
  });

  it("calls setFirstRunStep for Hello on entry", async () => {
    const set = vi.fn(() => Promise.resolve({ step: 0, hours_set: false, finished: false }));
    await open({ setFirstRunStep: set });
    expect(set).toHaveBeenCalledWith(0);
  });

  it("shows no exclamation mark in any copy", async () => {
    const user = userEvent.setup();
    const { dialog } = await open();
    expect(dialog.textContent).not.toContain("!");
    await user.click(within(dialog).getByRole("button", { name: /Import my games/ }));
    await within(dialog).findByRole("heading", { name: "Set up your profile" });
    expect(dialog.textContent).not.toContain("!");
    await user.click(within(dialog).getByRole("button", { name: "Skip for now" }));
    await within(dialog).findByRole("heading", { name: /^Found your\s*Steam library$/ });
    expect(dialog.textContent).not.toContain("!");
    await user.click(within(dialog).getByRole("button", { name: "Skip for now" }));
    await within(dialog).findByRole("heading", { name: "Where do you play?" });
    expect(dialog.textContent).not.toContain("!");
  });
});

describe("first run: router", () => {
  it("walks Hello, Profile, the Steam library, Stores and Evenings; every screen is recorded", async () => {
    const user = userEvent.setup();
    const set = vi.fn((step: number) => Promise.resolve({ step, hours_set: false, finished: false }));
    const { dialog } = await open({ setFirstRunStep: set });
    await user.click(within(dialog).getByRole("button", { name: /Import my games/ }));
    expect(await within(dialog).findByRole("heading", { name: "Set up your profile" })).toBeInTheDocument();
    expect(dialog.querySelector(".fr-step-of")).toHaveTextContent("Step 2 of 8");
    await user.click(within(dialog).getByRole("button", { name: /^Continue/ }));
    expect(await within(dialog).findByRole("heading", { name: /^Found your\s*Steam library$/ })).toBeInTheDocument();
    expect(dialog.querySelector(".fr-step-of")).toHaveTextContent("Step 3 of 8");
    await user.click(within(dialog).getByRole("button", { name: "Skip for now" }));
    expect(await within(dialog).findByRole("heading", { name: "Where do you play?" })).toBeInTheDocument();
    expect(dialog.querySelectorAll(".fr-dots span")).toHaveLength(8);
    expect(dialog.querySelectorAll('.fr-dots span[data-dot="current"], .fr-dots span[data-dot="done"]')).toHaveLength(4);
    expect(within(dialog).getByRole("button", { name: "Show a code" })).toBeInTheDocument();
    expect(within(dialog).getByText("Prices")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: /^Continue/ }));
    expect(await within(dialog).findByRole("heading", { name: "Hours a week" })).toBeInTheDocument();
    expect(set.mock.calls.map((c) => c[0])).toEqual([0, 8, 11, 1, 3]);
  });

  it("resumes from the stored step and Back and Escape go to the screen before", async () => {
    const user = userEvent.setup();
    const { dialog } = await open({ getFirstRunStep: () => Promise.resolve({ step: 3, hours_set: true, finished: false }) });
    expect(await within(dialog).findByRole("heading", { name: "Hours a week" })).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Back" }));
    expect(await within(dialog).findByRole("heading", { name: "Where do you play?" })).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: /^Continue/ }));
    await within(dialog).findByRole("heading", { name: "Hours a week" });
    await user.keyboard("{Escape}");
    expect(await within(dialog).findByRole("heading", { name: "Where do you play?" })).toBeInTheDocument();
  });

  it("a stored step the view cannot show lands on the next one", async () => {
    const withoutLighting = async () => {
      const v = await fixtureApi().getFirstRunView();
      return { ...v, steps: v.steps.filter((s) => s !== "lighting") };
    };
    const { dialog } = await open({ getFirstRunView: withoutLighting, getFirstRunStep: () => Promise.resolve({ step: 4, hours_set: true, finished: false }) });
    await waitFor(() => expect(dialog.dataset["step"]).toBe("reveal"));
  });

  it("a stored step 8 resumes on Profile, and Back from Stores returns through the Steam library step to it", async () => {
    const user = userEvent.setup();
    const { dialog } = await open({ getFirstRunStep: () => Promise.resolve({ step: 8, hours_set: false, finished: false }) });
    expect(await within(dialog).findByRole("heading", { name: "Set up your profile" })).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Skip for now" }));
    await within(dialog).findByRole("heading", { name: /^Found your\s*Steam library$/ });
    await user.click(within(dialog).getByRole("button", { name: "Skip for now" }));
    await within(dialog).findByRole("heading", { name: "Where do you play?" });
    await user.click(within(dialog).getByRole("button", { name: "Back" }));
    expect(await within(dialog).findByRole("heading", { name: /^Found your\s*Steam library$/ })).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Back" }));
    expect(await within(dialog).findByRole("heading", { name: "Set up your profile" })).toBeInTheDocument();
  });

  it("a stored step 11 resumes on the Steam library step", async () => {
    const { dialog } = await open({ getFirstRunStep: () => Promise.resolve({ step: 11, hours_set: false, finished: false }) });
    expect(await within(dialog).findByRole("heading", { name: /^Found your\s*Steam library$/ })).toBeInTheDocument();
  });

  it("on a phone, Start on this phone instead goes through the recording screens to Profile, and Back returns to Hello", async () => {
    const was = window.innerWidth;
    Object.defineProperty(window, "innerWidth", { configurable: true, value: 400 });
    try {
      const user = userEvent.setup();
      const { dialog } = await open({ getPlatformHints: () => Promise.resolve({ deck: false, game_mode: false, on_battery: null, phone: true }) });
      await user.click(await within(dialog).findByRole("button", { name: "Start on this phone instead" }));
      await user.click(await within(dialog).findByRole("button", { name: "Not now" }));
      expect(await within(dialog).findByRole("heading", { name: "Set up your profile" })).toBeInTheDocument();
      expect(within(dialog).getByText("Only on this phone. You can change it later in Settings.")).toBeInTheDocument();
      await user.keyboard("{Escape}");
      expect(await within(dialog).findByRole("button", { name: "Start on this phone instead" })).toBeInTheDocument();
      expect(within(dialog).queryByRole("button", { name: "Not now" })).toBeNull();
    } finally {
      Object.defineProperty(window, "innerWidth", { configurable: true, value: was });
    }
  });

  it("pairing from Hello ends setup and clears a name typed earlier", async () => {
    const was = window.innerWidth;
    Object.defineProperty(window, "innerWidth", { configurable: true, value: 400 });
    vi.stubGlobal("location", { ...window.location, search: "?scene=pair-paired" });
    sessionStorage.setItem("moth.firstrun.name", "Typed before pairing");
    try {
      const user = userEvent.setup();
      const skip = vi.fn(() => Promise.resolve());
      const { dialog } = await open({ skipFirstRun: skip, getPlatformHints: () => Promise.resolve({ deck: false, game_mode: false, on_battery: null, phone: true }) });
      await user.click(await within(dialog).findByRole("button", { name: "Open camera" }));
      await user.click(await screen.findByRole("button", { name: "Done" }));
      await waitFor(() => expect(skip).toHaveBeenCalled());
      expect(sessionStorage.getItem("moth.firstrun.name")).toBeNull();
    } finally {
      vi.unstubAllGlobals();
      sessionStorage.clear();
      Object.defineProperty(window, "innerWidth", { configurable: true, value: was });
    }
  });

  it("a stored step 2 from the old Sources screen resumes on Stores", async () => {
    const { dialog } = await open({ getFirstRunStep: () => Promise.resolve({ step: 2, hours_set: false, finished: false }) });
    expect(await within(dialog).findByRole("heading", { name: "Where do you play?" })).toBeInTheDocument();
  });

  it("Evenings sends the hours and week start when it continues", async () => {
    const user = userEvent.setup();
    const set = vi.fn((step: number) => Promise.resolve({ step, hours_set: true, finished: false }));
    const { dialog } = await open({ setFirstRunStep: set, getFirstRunStep: () => Promise.resolve({ step: 3, hours_set: true, finished: false }) });
    await within(dialog).findByRole("heading", { name: "Hours a week" });
    await user.click(within(dialog).getByRole("button", { name: "Continue" }));
    await within(dialog).findByRole("heading", { name: "Your library is loading" });
    expect(set).toHaveBeenLastCalledWith(4, { hoursPerWeek: 8, weekStart: "monday" });
  });

  it("Look around first finishes with the three picks, no start, the landing toast, and closes", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open({ getFirstRunStep: () => Promise.resolve({ step: 6, hours_set: true, finished: false }) });
    const finish = vi.spyOn(api, "finishFirstRun");
    sessionStorage.setItem("moth.firstrun.name", "Typed earlier");
    await within(dialog).findByRole("heading", { name: "Your first three" });
    await user.click(within(dialog).getByRole("button", { name: "Look around first" }));
    expect(finish).toHaveBeenCalledWith(["653530", "1135690", "1145360"], false, 8, "monday");
    expect(await screen.findByText(/Queue and hours a week are ready/)).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Set up Moth" })).not.toBeInTheDocument());
    expect(sessionStorage.getItem("moth.firstrun.name")).toBeNull();
  });
});

describe("first run: load failure", () => {
  it("shows the error with Retry and Skip setup when the view cannot be read, and Retry loads it", async () => {
    const user = userEvent.setup();
    let calls = 0;
    const fixture = fixtureApi();
    renderApp(
      "tonight",
      {
        getFirstRunView: () => (++calls === 1 ? Promise.reject(new Error("The library file is locked.")) : fixture.getFirstRunView()),
      },
      DUE,
    );
    const dialog = await screen.findByRole("dialog", { name: "Set up Moth" });
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("The library file is locked.");
    await user.click(within(dialog).getByRole("button", { name: "Retry" }));
    expect(await within(dialog).findByRole("heading", { level: 1 })).toHaveTextContent("Record");
  });

  it("Skip setup leaves first run when nothing can be read", async () => {
    const user = userEvent.setup();
    const skip = vi.fn(() => Promise.resolve());
    sessionStorage.setItem("moth.firstrun.name", "Typed earlier");
    renderApp("tonight", { getFirstRunView: () => Promise.reject(new Error("No view.")), skipFirstRun: skip }, DUE);
    const dialog = await screen.findByRole("dialog", { name: "Set up Moth" });
    await user.click(await within(dialog).findByRole("button", { name: "Skip setup" }));
    expect(skip).toHaveBeenCalledOnce();
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Set up Moth" })).not.toBeInTheDocument());
    expect(sessionStorage.getItem("moth.firstrun.name")).toBeNull();
  });
});
