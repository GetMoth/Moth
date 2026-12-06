import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { FirstRunFinished } from "../../bindings/FirstRunFinished";
import type { FirstRunView } from "../../bindings/FirstRunView";
import type { PlayResult } from "../../bindings/PlayResult";
import type { SyncProgress } from "../../bindings/SyncProgress";
import { DEFAULT_PREFS } from "../../shell/prefs";
import { renderApp, type Overrides } from "../../testApp";
import { FIRST_RUN_SCENES } from "../../api/fixtureFirstRun";
import { neighbour, resumeStep } from "./steps";
import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import type { FirstRunStep } from "../../bindings/FirstRunStep";
import shared from "../../api/fixtures/first_run/shared.json";

vi.mock("../rewind/share/browser", () => {
  const ctx = new Proxy({} as Record<string, unknown>, {
    get: (t, k: string) => (k === "measureText" ? (text: string) => ({ width: text.length * 8 }) : k === "createLinearGradient" || k === "createRadialGradient" ? () => ({ addColorStop() {} }) : k in t ? t[k] : () => {}),
    set: (t, k: string, v) => {
      t[k] = v;
      return true;
    },
  });
  const canvas = { getContext: () => ctx, toBlob: (cb: (b: Blob | null) => void) => cb(new Blob(["png"], { type: "image/png" })) };
  return { browserDeps: { fontsReady: () => Promise.resolve(), load: () => Promise.resolve(null), makeCanvas: () => canvas } };
});

const DUE = { display: DEFAULT_PREFS, onboarding_done: false, first_run_due: true, language: "en", rtl: false };
const ORDINAL = { hello: 0, stores: 1, sources: 2, evenings: 3, lighting: 4, reveal: 5, first_three: 6, starts_tonight: 7 } as const;
type At = keyof typeof ORDINAL;

const scenes = import.meta.glob<FirstRunView>("../../api/fixtures/first_run/*.json", { eager: true, import: "default" });
const scene = (name: string): FirstRunView => structuredClone(scenes[`../../api/fixtures/first_run/${name}.json`]!);

beforeEach(() => {
  document.documentElement.dataset.motion = "reduce";
});
afterEach(() => {
  document.documentElement.removeAttribute("data-motion");
  vi.unstubAllGlobals();
});

async function openAt(sceneName: string, step: At, overrides: Overrides = {}) {
  vi.stubGlobal("location", { ...window.location, search: `?firstrun=${sceneName}` });
  const view = renderApp("tonight", { getFirstRunStep: () => Promise.resolve({ step: ORDINAL[step], hours_set: true, finished: false }), ...overrides }, DUE);
  const dialog = await screen.findByRole("dialog", { name: "Set up Moth" });
  await waitFor(() => expect(within(dialog).getAllByRole("button").length).toBeGreaterThan(0));
  return { ...view, dialog };
}

const importingView = (): FirstRunView => {
  const v = scene("no_stores");
  v.case = "importing";
  v.steps = ["hello", "stores", "sources", "evenings", "lighting"];
  v.no_stores = null;
  v.lighting = { ...scene("usual").lighting!, covers: [], can_see: false, counters: [{ text: "Your games are still loading", count: null, number: "", separator: "", unit: "", label: "Your games are still loading" }] };
  return v;
};

function liveView(first: FirstRunView) {
  let current = first;
  let emit: (p: SyncProgress) => void = () => {};
  const overrides: Overrides = {
    getFirstRunView: () => Promise.resolve(structuredClone(current)),
    onSyncProgress: (cb) => {
      emit = cb;
      return () => {};
    },
  };
  const change = async (next: FirstRunView) => {
    current = next;
    await act(async () => {
      emit({ store: "all", phase: "library", done: 1, total: 2, text: "", chip: "", line: [] } satisfies SyncProgress);
      await new Promise((r) => setTimeout(r, 600));
    });
  };
  return { overrides, change };
}

describe("steps by ordinal", () => {
  it("finds the neighbour of a step the list no longer has", () => {
    const steps = ["hello", "stores", "sources", "evenings", "lighting"] as const;
    expect(neighbour(steps, "starts_tonight", -1)).toBe("lighting");
    expect(neighbour(steps, "starts_tonight", 1)).toBeNull();
    expect(neighbour(steps, "reveal", -1)).toBe("lighting");
    expect(neighbour(steps, "stores", 1)).toBe("sources");
    expect(resumeStep(7, steps)).toBe("lighting");
  });

  it("a phone resumes an older saved step through Rust's phone_resume table, never further back", () => {
    const phoneSteps: FirstRunStep[] = ["sync", "phone_games", "stores", "profile"];
    const table = (shared as unknown as FirstRunCopy).phone_resume;
    const at = (n: number) => resumeStep(n, phoneSteps, table);
    expect([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10].map(at)).toEqual(["sync", "stores", "stores", "profile", "profile", "profile", "profile", "profile", "profile", "sync", "phone_games"]);
  });
});

describe("first run: the list of steps changes under the person", () => {
  it("starts tonight gives way to the last step when the import fills the library, and Back still works", async () => {
    const user = userEvent.setup();
    const live = liveView(scene("no_stores"));
    const { dialog } = await openAt("no_stores", "starts_tonight", live.overrides);
    expect(within(dialog).getByRole("heading", { name: "Moth starts from today" })).toBeInTheDocument();
    await live.change(scene("usual"));
    expect(await within(dialog).findByRole("button", { name: /Start with/ })).toBeInTheDocument();
    expect(dialog.dataset["step"]).toBe("first_three");
    await user.click(within(dialog).getByRole("button", { name: "Back" }));
    expect(await within(dialog).findByRole("heading", { name: /^[\d,]+ games?$/ })).toBeInTheDocument();
  });

  it("a store still importing keeps the person on the lighting screen rather than a blank one", async () => {
    const user = userEvent.setup();
    const live = liveView(scene("no_stores"));
    const { dialog } = await openAt("no_stores", "starts_tonight", live.overrides);
    await live.change(importingView());
    await waitFor(() => expect(dialog.dataset["step"]).toBe("lighting"));
    expect(within(dialog).getByText("Your games are still loading")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Back" }));
    expect(await within(dialog).findByRole("heading", { name: "Hours a week" })).toBeInTheDocument();
  });

  it("lighting moves to starts tonight when the import ends with nothing", async () => {
    const live = liveView(importingView());
    const { dialog } = await openAt("usual", "lighting", live.overrides);
    await within(dialog).findByText("Your games are still loading");
    await live.change(scene("no_stores"));
    expect(await within(dialog).findByRole("heading", { name: "Moth starts from today" })).toBeInTheDocument();
  });

  it("growing the list leaves the person where they are", async () => {
    const live = liveView(importingView());
    const { dialog } = await openAt("usual", "lighting", live.overrides);
    await live.change(scene("usual"));
    expect(dialog.dataset["step"]).toBe("lighting");
    expect(within(dialog).getByRole("button", { name: "See what's in it" })).toBeInTheDocument();
  });
});

describe("first run: a step whose view part is missing", () => {
  it("shows Loading with a Continue that moves on", async () => {
    const user = userEvent.setup();
    const v = scene("usual");
    v.lighting = null;
    const { dialog } = await openAt("usual", "lighting", { getFirstRunView: () => Promise.resolve(structuredClone(v)) });
    expect(await within(dialog).findByText("Loading…")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Continue" }));
    expect(await within(dialog).findByRole("heading", { name: /^[\d,]+ games?$/ })).toBeInTheDocument();
  });

  it("on the last step its Continue finishes setup with nothing picked", async () => {
    const user = userEvent.setup();
    const v = scene("usual");
    v.first_three = null;
    const { dialog, api } = await openAt("usual", "first_three", { getFirstRunView: () => Promise.resolve(structuredClone(v)) });
    const finish = vi.spyOn(api, "finishFirstRun");
    await within(dialog).findByText("Loading…");
    await user.click(within(dialog).getByRole("button", { name: "Continue" }));
    expect(finish).toHaveBeenCalledWith([], false, 8, "monday");
  });
});

describe("first run: no step renders blank", () => {
  const steps: At[] = ["hello", "stores", "sources", "evenings", "lighting", "reveal", "first_three", "starts_tonight"];
  for (const name of FIRST_RUN_SCENES) {
    for (const step of steps) {
      it(`${name} at ${step}`, async () => {
        const { dialog } = await openAt(name, step);
        await waitFor(() => {
          expect(within(dialog).getAllByRole("button").length).toBeGreaterThan(0);
          expect(dialog.textContent?.trim().length).toBeGreaterThan(10);
        });
      });
    }
  }
});

describe("first run: a start that failed is said", () => {
  const finished = (extra: Partial<FirstRunFinished>): FirstRunFinished => ({ toast: "Queue and hours a week are ready.", undo: "firstrun-1", play: null, play_error: null, ...extra });
  const play = (extra: Partial<PlayResult>): PlayResult => ({ launched: false, started: false, timer: false, confirm: null, problem: null, umu: null, message: "", status: { alive: true, open_sessions: [], live: null, elsewhere: null, detection_paused_until: null } as PlayResult["status"], ...extra });

  async function startFirst(result: FirstRunFinished) {
    const user = userEvent.setup();
    const { dialog } = await openAt("usual", "first_three", { finishFirstRun: () => Promise.resolve(result) });
    await user.click(within(dialog).getByRole("button", { name: /^Start with/ }));
  }

  it("a play_error follows the landing toast in plain words", async () => {
    await startFirst(finished({ play_error: "Moth couldn't open the Steam launcher." }));
    expect(await screen.findByText(/Queue and hours a week are ready\. Moth couldn't open the Steam launcher\./)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Undo" })).toBeInTheDocument();
  });

  it("a play problem is said the same way", async () => {
    await startFirst(finished({ play: play({ problem: "Hades isn't installed." }) }));
    expect(await screen.findByText(/Queue and hours a week are ready\. Hades isn't installed\./)).toBeInTheDocument();
  });

  it("a start that worked leaves only the landing toast", async () => {
    await startFirst(finished({ play: play({ launched: true }) }));
    const toast = await screen.findByText(/Queue and hours a week are ready/);
    expect(toast.textContent).toBe("Queue and hours a week are ready.");
  });
});
