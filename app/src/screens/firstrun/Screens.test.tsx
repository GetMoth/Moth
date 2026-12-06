import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fixtureApi } from "../../api/fixture";
import { setCoverUrls } from "../../components/coverImage";
import { DEFAULT_PREFS } from "../../shell/prefs";
import { renderApp, type Overrides } from "../../testApp";
import { FIELD_DOM_MAX } from "./fieldLayout";
import { nextOption } from "./picks";

vi.mock("../rewind/share/browser", () => {
  const ctx = new Proxy({} as Record<string, unknown>, {
    get: (t, k: string) => (k === "measureText" ? (text: string) => ({ width: text.length * 8 }) : k === "createLinearGradient" || k === "createRadialGradient" ? () => ({ addColorStop() {} }) : k in t ? t[k] : () => {}),
    set: (t, k: string, v) => {
      t[k] = v;
      return true;
    },
  });
  const canvas = { getContext: () => ctx, toBlob: (cb: (b: Blob | null) => void) => cb(new Blob(["png"], { type: "image/png" })) };
  return {
    browserDeps: {
      fontsReady: () => Promise.resolve(),
      load: () => Promise.resolve(null),
      makeCanvas: () => canvas,
    },
  };
});

const DUE = { display: DEFAULT_PREFS, onboarding_done: false, first_run_due: true, language: "en", rtl: false };
const STEP = { stores: 1, evenings: 3, lighting: 4, reveal: 5, first_three: 6, starts_tonight: 7 } as const;

beforeEach(() => {
  document.documentElement.dataset.motion = "reduce";
});
afterEach(() => {
  document.documentElement.removeAttribute("data-motion");
  vi.unstubAllGlobals();
});

async function openAt(scene: string, step: keyof typeof STEP, overrides: Overrides = {}) {
  vi.stubGlobal("location", { ...window.location, search: `?firstrun=${scene}` });
  const view = renderApp("tonight", { getFirstRunStep: () => Promise.resolve({ step: STEP[step], hours_set: true, finished: false }), ...overrides }, DUE);
  const dialog = await screen.findByRole("dialog", { name: "Set up Moth" });
  await within(dialog).findAllByRole("heading");
  return { ...view, dialog };
}

describe("Evenings", () => {
  it("steps by one hour inside the limits Rust gives and shows its worked example", async () => {
    const user = userEvent.setup();
    const { dialog } = await openAt("usual", "evenings");
    const minus = within(dialog).getByRole("button", { name: "Fewer hours" });
    const plus = within(dialog).getByRole("button", { name: "More hours" });
    expect(dialog.querySelector(".fr-stepper-n")).toHaveTextContent("8h");
    expect(within(dialog).getByText(/At 8h a week, a 12-hour game takes about 2 weeks/)).toBeInTheDocument();
    for (let i = 0; i < 6; i++) await user.click(minus);
    await waitFor(() => expect(minus).toBeDisabled());
    expect(dialog.querySelector(".fr-stepper-n")).toHaveTextContent("2h");
    expect(within(dialog).getByText(/At 2h a week, a 12-hour game takes about 6 weeks/)).toBeInTheDocument();
    for (let i = 0; i < 78; i++) await user.click(plus);
    await waitFor(() => expect(plus).toBeDisabled());
    expect(dialog.querySelector(".fr-stepper-n")).toHaveTextContent("80h");
  }, 30000);

  it("Continue sends the hours and the week start", async () => {
    const user = userEvent.setup();
    const set = vi.fn((step: number) => Promise.resolve({ step, hours_set: true, finished: false }));
    const { dialog } = await openAt("usual", "evenings", { setFirstRunStep: set });
    await user.click(within(dialog).getByRole("button", { name: "More hours" }));
    await user.click(within(dialog).getByRole("button", { name: "More hours" }));
    await user.click(within(dialog).getByRole("radio", { name: "Sunday" }));
    await user.click(within(dialog).getByRole("button", { name: "Continue" }));
    await within(dialog).findByRole("heading", { name: "Your library is loading" });
    expect(set).toHaveBeenLastCalledWith(4, { hoursPerWeek: 10, weekStart: "sunday" });
  });

  it("Skip, use 8h is a real answer: it sends 8 whatever the stepper held", async () => {
    const user = userEvent.setup();
    const set = vi.fn((step: number) => Promise.resolve({ step, hours_set: true, finished: false }));
    const { dialog } = await openAt("usual", "evenings", { setFirstRunStep: set });
    for (let i = 0; i < 4; i++) await user.click(within(dialog).getByRole("button", { name: "More hours" }));
    await user.click(within(dialog).getByRole("button", { name: "Skip, use 8h" }));
    await within(dialog).findByRole("heading", { name: "Your library is loading" });
    expect(set).toHaveBeenLastCalledWith(4, { hoursPerWeek: 8, weekStart: "monday" });
  });
});

describe("Lighting up", () => {
  it("counts each number with its source, lists the stores and brightens covers from the view", async () => {
    const { dialog, api } = await openAt("usual", "lighting");
    const v = await api.getFirstRunView();
    for (const c of v.lighting!.counters) expect(within(dialog).getByRole("group", { name: c.text })).toBeInTheDocument();
    expect(within(dialog).getByText("Steam 812")).toBeInTheDocument();
    expect(within(dialog).getByText("Epic 179")).toBeInTheDocument();
    const covers = dialog.querySelectorAll<HTMLElement>(".fr-lgrid .fr-cv");
    expect(covers).toHaveLength(Math.min(v.lighting!.covers.length, FIELD_DOM_MAX));
    const dim = Array.from(dialog.querySelectorAll<HTMLElement>('.fr-cv[data-lit="false"] .m-cover-art'));
    expect(dim.length).toBeGreaterThan(0);
    for (const el of dim) expect(el.style.filter).toContain("brightness(0.62)");
    expect(within(dialog).queryByText(/Showing 600/)).not.toBeInTheDocument();
    expect(dialog.querySelectorAll(".fr-cv[data-hero]")).toHaveLength(1);
    expect(within(dialog).getByRole("button", { name: "See what's in it" })).toBeEnabled();
  });

  it("the title and foot take their layout from the page's own pixels, larger text included", async () => {
    const { dialog } = await openAt("usual", "lighting");
    const head = dialog.querySelector(".fr-lhead")!;
    const foot = dialog.querySelector(".fr-lfoot")!;
    const was = { w: window.innerWidth, h: window.innerHeight };
    const size = (w: number, h: number, zoom: number) => {
      Object.defineProperty(window, "innerWidth", { configurable: true, value: w });
      Object.defineProperty(window, "innerHeight", { configurable: true, value: h });
      if (zoom === 1) document.documentElement.style.removeProperty("--ui-zoom");
      else document.documentElement.style.setProperty("--ui-zoom", String(zoom));
      fireEvent(window, new Event("resize"));
    };
    try {
      for (const [w, h, zoom, fit] of [
        [1440, 900, 1, null],
        [1280, 720, 1, null],
        [1230, 800, 1, "compact"],
        [1024, 640, 1, "compact"],
        [960, 600, 1, "compact"],
        [1280, 500, 1, "compact"],
        [800, 360, 1, "compact"],
        [412, 915, 1, "narrow"],
        [1366, 768, 1.25, "compact"],
        [1280, 720, 1.25, "compact"],
        [1600, 1000, 1.25, null],
        [1280, 1024, 1.5, "narrow"],
      ] as const) {
        size(w, h, zoom);
        await waitFor(() => expect(foot.getAttribute("data-fit")).toBe(fit));
        expect(head.getAttribute("data-fit")).toBe(fit);
      }
    } finally {
      size(was.w, was.h, 1);
    }
  });

  it("a language whose counters spill past the full foot gets the compact row from the measured foot, and keeps it without flipping", async () => {
    // jsdom draws nothing, so the foot's parts are modelled from the counters Rust wrote: each number and its unit on one line (40 page
    // pixels a character at the full size, 21 at the compact one), then the gap and the side, sized so English fits from 1240.
    const model = (foot: Element) => {
      const compact = foot.getAttribute("data-fit") === "compact";
      const chars = [...foot.querySelectorAll(".fr-counter-n")].reduce((sum, n) => sum + [...(n.textContent ?? "")].length, 0);
      const counters = chars * (compact ? 21 : 40);
      const sideAt = counters + (compact ? 24 : 72);
      const side = compact ? 396 : 416;
      return { counters, sideAt, side, content: sideAt + side, box: window.innerWidth - (compact ? 48 : 192) };
    };
    const inFoot = (el: Element) => (el.parentElement?.classList.contains("fr-lfoot") ? el.parentElement : null);
    const offsetLeft = vi.spyOn(HTMLElement.prototype, "offsetLeft", "get").mockImplementation(function (this: HTMLElement) {
      const foot = inFoot(this);
      return foot && this.classList.contains("fr-lside") ? model(foot).sideAt : 0;
    });
    const offsetWidth = vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockImplementation(function (this: HTMLElement) {
      const foot = inFoot(this);
      return !foot ? 0 : this.classList.contains("fr-lside") ? model(foot).side : model(foot).counters;
    });
    const client = vi.spyOn(Element.prototype, "clientWidth", "get").mockImplementation(function (this: Element) {
      return this.classList.contains("fr-lfoot") ? model(this).box : 0;
    });
    const observers = new Set<(entries: unknown[]) => void>();
    vi.stubGlobal(
      "ResizeObserver",
      class {
        constructor(private cb: (entries: unknown[]) => void) {}
        observe() {
          observers.add(this.cb);
        }
        disconnect() {
          observers.delete(this.cb);
        }
      },
    );
    const resized = () => act(() => observers.forEach((cb) => cb([])));
    const was = { w: window.innerWidth, h: window.innerHeight };
    const size = (w: number, h: number) => {
      Object.defineProperty(window, "innerWidth", { configurable: true, value: w });
      Object.defineProperty(window, "innerHeight", { configurable: true, value: h });
      fireEvent(window, new Event("resize"));
    };
    try {
      const fits: Record<string, (string | null)[]> = {};
      for (const lang of ["en", "de", "hu", "ja", "ar", "ru"]) {
        for (const [w, h] of [[1240, 700], [1366, 768]] as const) {
          size(w, h);
          vi.stubGlobal("location", { ...window.location, search: `?firstrun=usual&lang=${lang}` });
          const prefs = { ...DUE, display: { ...DEFAULT_PREFS, reduce_motion: true } };
          const view = renderApp("tonight", { getFirstRunStep: () => Promise.resolve({ step: STEP.lighting, hours_set: true, finished: false }) }, prefs);
          const foot = await waitFor(() => {
            const el = document.querySelector(".fr-lfoot");
            expect(el?.querySelectorAll(".fr-counter-n")).toHaveLength(3);
            return el!;
          });
          const hours = [...foot.querySelectorAll(".fr-counter-n")][1]!;
          await waitFor(() => expect(hours.closest(".fr-counter")?.getAttribute("aria-label")?.startsWith(hours.textContent ?? "-"), `${lang}: the hours and their unit as Rust wrote them, in the one nowrap element`).toBe(true));
          resized();
          await waitFor(() => expect(model(foot).content).toBeLessThanOrEqual(model(foot).box));
          const settled = foot.getAttribute("data-fit");
          for (let i = 0; i < 3; i++) resized();
          expect(foot.getAttribute("data-fit"), `${lang} ${w}`).toBe(settled);
          const chars = [...foot.querySelectorAll(".fr-counter-n")].reduce((sum, n) => sum + [...(n.textContent ?? "")].length, 0);
          expect(settled, `${lang} ${w}: full whenever it holds its counters`).toBe(chars * 40 + 488 <= w - 192 ? null : "compact");
          (fits[lang] ??= []).push(settled);
          view.unmount();
        }
      }
      expect([fits.en, fits.de]).toEqual([
        [null, null],
        ["compact", "compact"],
      ]);
    } finally {
      offsetLeft.mockRestore();
      offsetWidth.mockRestore();
      client.mockRestore();
      size(was.w, was.h);
    }
  }, 30000);

  it("the most played game keeps the one swarm behind it", async () => {
    document.documentElement.removeAttribute("data-motion");
    const { dialog } = await openAt("usual", "lighting");
    expect(dialog.querySelectorAll("canvas")).toHaveLength(1);
    expect(dialog.querySelector(".fr-cv[data-hero] canvas")).not.toBeNull();
  });

  it("is not enabled until one store has finished", async () => {
    const waiting = async () => {
      const v = await fixtureApi().getFirstRunView();
      v.lighting!.can_see = false;
      return v;
    };
    const { dialog } = await openAt("usual", "lighting", { getFirstRunView: waiting });
    expect(within(dialog).getByRole("button", { name: "See what's in it" })).toBeDisabled();
  });

  it("a huge library shows the 600 sample and says so", async () => {
    const { dialog } = await openAt("huge", "lighting");
    expect(within(dialog).getByText("Showing 600 of 5,012 covers")).toBeInTheDocument();
    expect(dialog.querySelectorAll(".fr-lgrid .fr-cv")).toHaveLength(FIELD_DOM_MAX);
    expect(dialog.querySelectorAll(".fr-cv[data-hero]")).toHaveLength(1);
  });

  it("the import bar reads with no total, then counts stored covers, then says everything is in", async () => {
    const reading = (await openAt("wall_reading", "lighting")).dialog;
    const bar = within(reading).getByRole("progressbar", { name: "Import progress" });
    expect(bar).toHaveAttribute("data-state", "reading");
    expect(bar).toHaveTextContent("Reading your games from Steam, GOG and Epic");
    expect(bar).not.toHaveAttribute("aria-valuenow");
    expect(bar).not.toHaveAttribute("aria-valuemax");
    expect(bar.querySelector(".fr-ibar-pct")).toBeNull();
    expect(bar.querySelector<HTMLElement>(".fr-ibar-track i")!.style.width).toBe("");
  });

  it("while covers are stored the bar fills by the real count and the title still says loading", async () => {
    const { dialog, api } = await openAt("wall_covers", "lighting");
    const p = (await api.getFirstRunView()).lighting!.progress;
    const bar = within(dialog).getByRole("progressbar", { name: "Import progress" });
    expect(bar).toHaveAttribute("data-state", "covers");
    expect(bar).toHaveAttribute("aria-valuenow", String(p.stored));
    expect(bar).toHaveAttribute("aria-valuemax", "60");
    expect(bar).toHaveAttribute("aria-valuetext", p.label);
    expect(bar.querySelector("b")).toHaveTextContent(String(p.stored));
    expect(bar).toHaveTextContent(`Storing covers · ${p.stored} of 60`);
    expect(bar.querySelector(".fr-ibar-pct")).toHaveTextContent(p.percent_label!);
    expect(bar.querySelector<HTMLElement>(".fr-ibar-track i")!.style.width).toBe(`${(100 * p.stored) / 60}%`);
    expect(within(dialog).getByRole("heading", { name: "Your library is loading" })).toBeInTheDocument();
  });

  it("with everything in the bar is full and the title says the library is ready", async () => {
    const { dialog } = await openAt("wall_done", "lighting");
    const bar = within(dialog).getByRole("progressbar", { name: "Import progress" });
    expect(bar).toHaveAttribute("data-state", "done");
    expect(bar).toHaveTextContent("All 60 games and covers are in");
    expect(bar.querySelector(".fr-ibar-pct")).toHaveTextContent("100%");
    expect(bar.querySelector<HTMLElement>(".fr-ibar-track i")!.style.width).toBe("100%");
    expect(within(dialog).getByRole("heading", { name: "Your library is ready" })).toBeInTheDocument();
  });

  it("a 60-game wall is sized to the library and each cover keeps its placeholder until its picture loads", async () => {
    setCoverUrls({ "413150": "https://cdn.example/413150.jpg" });
    const { dialog } = await openAt("wall_done", "lighting");
    const wall = dialog.querySelector<HTMLElement>(".fr-lgrid")!;
    expect(wall.querySelectorAll(".fr-cv")).toHaveLength(60);
    expect(Number.parseFloat(wall.style.getPropertyValue("--cv-w"))).toBeGreaterThan(92);
    const hero = wall.querySelector<HTMLElement>(".fr-cv[data-hero]")!;
    const real = hero.querySelector<HTMLElement>(".fr-cv-real")!;
    expect(hero.querySelectorAll(".m-cover-art")[0]!.getAttribute("style")).toContain("saturate(0.4)");
    expect(real).not.toHaveAttribute("data-in");
    fireEvent.load(real.querySelector("img")!);
    expect(real).toHaveAttribute("data-in");
    expect(wall.querySelectorAll(".fr-cv-real")).toHaveLength(1);
    setCoverUrls({});
  });

  it("a tiny library is five large covers with their hours under each", async () => {
    const { dialog } = await openAt("tiny", "lighting");
    expect(dialog.querySelector(".fr-lgrid")).toBeNull();
    const items = dialog.querySelectorAll(".fr-shelf-item");
    expect(items).toHaveLength(5);
    const heights = Array.from(items).map((i) => Number.parseInt(i.querySelector<HTMLElement>(".fr-shelf-cover")!.style.height, 10));
    expect(heights).toEqual([...heights].sort((a, b) => b - a));
    expect(Array.from(items).map((i) => i.querySelector("figcaption")?.textContent)).toEqual(["96h", "52h", "41h", "23h", "Not started"]);
    expect(within(dialog).getByRole("group", { name: "5 games, from Steam" })).toBeInTheDocument();
    expect(within(dialog).queryByRole("progressbar")).toBeNull();
  });
});

describe("Backlog", () => {
  it("shows the big number, four stats, the closing line and the lit game with its one line", async () => {
    const { dialog, api } = await openAt("usual", "reveal");
    const r = (await api.getFirstRunView()).reveal!;
    expect(within(dialog).getByRole("heading", { name: "1,250 games" })).toBeInTheDocument();
    expect(dialog.querySelectorAll(".fr-stats li")).toHaveLength(4);
    expect(within(dialog).getByText(r.sub)).toBeInTheDocument();
    expect(within(dialog).getByText(/Start here\.$/)).toBeInTheDocument();
    expect(within(dialog).getByRole("img", { name: "Stardew Valley" })).toBeInTheDocument();
    expect(within(dialog).getByText("More than your next 15 games put together.")).toBeInTheDocument();
    expect(dialog.querySelector(".fr-foilcard")).not.toBeNull();
    expect(within(dialog).getByRole("button", { name: "Save as image" })).toBeInTheDocument();
    expect(dialog.textContent).not.toContain("!");
  });

  it("a tiny library has three stats", async () => {
    const { dialog } = await openAt("tiny", "reveal");
    expect(dialog.querySelectorAll(".fr-stats li")).toHaveLength(3);
  });

  it("Show me where to start goes to the first three", async () => {
    const user = userEvent.setup();
    const { dialog } = await openAt("usual", "reveal");
    await user.click(within(dialog).getByRole("button", { name: "Show me where to start" }));
    expect(await within(dialog).findByRole("heading", { name: "Your first three" })).toBeInTheDocument();
  });
});

describe("Your first three", () => {
  it("draws three picks with position, tag, time, source and reason, and the plan line", async () => {
    const { dialog } = await openAt("usual", "first_three");
    const cards = dialog.querySelectorAll(".fr-pick");
    expect(cards).toHaveLength(3);
    expect(cards[0]).toHaveTextContent("Nearly done");
    expect(cards[0]).toHaveTextContent("~1.6h left");
    expect(cards[1]).toHaveTextContent("installed, never started");
    expect(cards[2]).toHaveTextContent("Closest to your most-played genre, Action.");
    expect(within(dialog).getByText(/All three dates are estimates/)).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Start with Return of the Obra Dinn" })).toHaveFocus();
  });

  it("Swap cycles a slot through its alternates, never onto a game another slot shows, and swaps the stale plan line for Rust's honest one", async () => {
    const user = userEvent.setup();
    const { dialog } = await openAt("usual", "first_three");
    const swap = within(dialog).getByRole("button", { name: "Swap Unpacking" });
    await user.click(swap);
    const second = () => dialog.querySelectorAll(".fr-pick")[1]!;
    expect(second()).toHaveTextContent("Sample game 0000");
    expect(second()).toHaveTextContent("~5h");
    expect(within(dialog).queryByText(/All three dates are estimates/)).not.toBeInTheDocument();
    expect(within(dialog).getByText("Dates change as you swap. They're set once you start.")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Swap Sample game 0000" }));
    expect(second()).toHaveTextContent("Sample game 0528");
    await user.click(within(dialog).getByRole("button", { name: "Swap Sample game 0528" }));
    await user.click(within(dialog).getByRole("button", { name: "Swap Sample game 1056" }));
    expect(second()).toHaveTextContent("Unpacking");
    expect(within(dialog).getByRole("button", { name: "Swap Return of the Obra Dinn" })).toBeDisabled();
  });

  it("nextOption skips games taken by other slots and stays put with nothing else", () => {
    const o = (appid: string) => ({ appid, name: appid, left_hours: 1, left_label: "~1h", source_line: "", why: "" });
    const options = [o("a"), o("b"), o("c")];
    expect(nextOption(options, 0, new Set(["b"]))).toBe(2);
    expect(nextOption(options, 2, new Set())).toBe(0);
    expect(nextOption(options, 0, new Set(["b", "c"]))).toBe(0);
    expect(nextOption([o("a")], 0, new Set())).toBe(0);
  });

  it("Start with the first game finishes with the picks and start on, using the stored hours", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await openAt("usual", "first_three");
    const finish = vi.spyOn(api, "finishFirstRun");
    await user.click(within(dialog).getByRole("button", { name: "Start with Return of the Obra Dinn" }));
    expect(finish).toHaveBeenCalledWith(["653530", "1135690", "1145360"], true, 8, "monday");
    expect(await screen.findByText(/Queue and hours a week are ready/)).toBeInTheDocument();
  });

  it("Look around first finishes without starting anything, and a Swap is what finishes", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await openAt("usual", "first_three");
    const finish = vi.spyOn(api, "finishFirstRun");
    await user.click(within(dialog).getByRole("button", { name: "Swap Unpacking" }));
    await user.click(within(dialog).getByRole("button", { name: "Look around first" }));
    expect(finish).toHaveBeenCalledWith(["653530", "900000", "1145360"], false, 8, "monday");
  });

  it("a pick with no length yet says Estimating…", async () => {
    const { dialog } = await openAt("estimates_loading", "first_three");
    expect(dialog.querySelectorAll(".fr-pick")[2]).toHaveTextContent("Estimating…");
  });

  it("a missing slot says Your first two", async () => {
    const { dialog } = await openAt("tiny", "first_three");
    expect(within(dialog).getByRole("heading", { name: "Your first two" })).toBeInTheDocument();
    expect(dialog.querySelectorAll(".fr-pick")).toHaveLength(2);
    expect(within(dialog).getByRole("button", { name: "Start with Celeste" })).toBeInTheDocument();
  });
});

describe("No stores", () => {
  it("skips the reveal and the first three, offers Add a game and finishes with nothing picked", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await openAt("no_stores", "evenings");
    await user.click(within(dialog).getByRole("button", { name: "Continue" }));
    expect(await within(dialog).findByRole("heading", { name: "Moth starts from today" })).toBeInTheDocument();
    expect(dialog.querySelectorAll(".fr-things li")).toHaveLength(3);
    expect(within(dialog).queryByRole("heading", { name: "Backlog" })).not.toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Connect a store" }));
    expect(await within(dialog).findByRole("heading", { name: "Where do you play?" })).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Continue" }));
    await user.click(await within(dialog).findByRole("button", { name: "Continue" }));
    const finish = vi.spyOn(api, "finishFirstRun");
    await user.click(await within(dialog).findByRole("button", { name: "Look around first" }));
    expect(finish).toHaveBeenCalledWith([], false, 8, "monday");
  });

  it("Add a game you're playing opens the ordinary add dialog", async () => {
    const user = userEvent.setup();
    const { dialog } = await openAt("no_stores", "starts_tonight");
    await user.click(within(dialog).getByRole("button", { name: "Add a game you're playing" }));
    expect(await screen.findByRole("dialog", { name: /Add a game/i })).toBeInTheDocument();
  });
});

describe("landing and prompts", () => {
  it("Undo on the landing toast brings first run back", async () => {
    const user = userEvent.setup();
    const { dialog } = await openAt("usual", "first_three");
    await user.click(within(dialog).getByRole("button", { name: "Look around first" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Set up Moth" })).not.toBeInTheDocument());
    await user.click(await screen.findByRole("button", { name: "Undo" }));
    expect(await screen.findByRole("dialog", { name: "Set up Moth" })).toBeInTheDocument();
  });

  it("the arrivals question waits until first run ends", async () => {
    const user = userEvent.setup();
    const { dialog } = await openAt("usual", "first_three", { getArrivals: () => fixtureApi().getArrivals() });
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.queryByRole("dialog", { name: "3 games arrived from Epic" })).not.toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Look around first" }));
    expect(await screen.findByRole("dialog", { name: "3 games arrived from Epic" })).toBeInTheDocument();
  });
});

describe("keyboard and controller actions", () => {
  it("firstrun-primary on First three is Start: one press finishes setup with the first game started", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await openAt("usual", "first_three");
    const finish = vi.spyOn(api, "finishFirstRun");
    (dialog.querySelector(".fr-primary") as HTMLElement).blur();
    await user.keyboard("{Enter}");
    expect(finish).toHaveBeenCalledWith(["653530", "1135690", "1145360"], true, 8, "monday");
  });

  it("firstrun-swap swaps the card holding focus, and the first card that can swap when none has", async () => {
    const user = userEvent.setup();
    const { dialog } = await openAt("usual", "first_three");
    within(dialog).getByRole("button", { name: "Swap Unpacking" }).focus();
    await user.keyboard("x");
    expect(dialog.querySelectorAll(".fr-pick")[1]).toHaveTextContent("Sample game 0000");
    (document.activeElement as HTMLElement).blur();
    await user.keyboard("x");
    expect(dialog.querySelectorAll(".fr-pick")[1]).toHaveTextContent("Sample game 0528");
    expect(dialog.querySelectorAll(".fr-pick")[0]).toHaveTextContent("Return of the Obra Dinn");
  });

  it("firstrun-back goes to the screen before from First three, and PageDown moves a screen on from the reveal", async () => {
    const user = userEvent.setup();
    const { dialog } = await openAt("usual", "reveal");
    (document.activeElement as HTMLElement).blur();
    await user.keyboard("{PageDown}");
    expect(await within(dialog).findByRole("heading", { name: "Your first three" })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(await within(dialog).findByRole("heading", { name: /games$/ })).toBeInTheDocument();
  });

  it("Escape closes the share panel and not the screen under it", async () => {
    const user = userEvent.setup();
    const { dialog } = await openAt("usual", "reveal");
    await user.click(within(dialog).getByRole("button", { name: "Save as image" }));
    const panel = await screen.findByRole("dialog", { name: "Save as image" });
    await user.keyboard("{Escape}");
    await waitFor(() => expect(panel).not.toBeInTheDocument());
    expect(within(dialog).getByRole("heading", { name: /games$/ })).toBeInTheDocument();
  });
});

describe("Save as image", () => {
  it("offers Portrait and Landscape with their sizes and a Show my name switch that is on, and saves through the API with no path", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await openAt("usual", "reveal");
    const saved = vi.spyOn(api, "saveShareImage");
    await user.click(within(dialog).getByRole("button", { name: "Save as image" }));
    const panel = await screen.findByRole("dialog", { name: "Save as image" });
    expect(within(panel).getByRole("button", { name: /Portrait/ })).toHaveTextContent("1080×1350");
    expect(within(panel).getByRole("button", { name: /Landscape/ })).toHaveTextContent("1920×1080");
    expect(within(panel).getByRole("switch", { name: "Show my name" })).toBeChecked();
    expect(within(panel).getByText("Nothing is posted. Saved on this computer.")).toBeInTheDocument();
    await user.click(within(panel).getByRole("switch", { name: "Show my name" }));
    expect(within(panel).getByRole("switch", { name: "Show my name" })).not.toBeChecked();
    await user.click(within(panel).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(saved).toHaveBeenCalled());
    expect(saved.mock.calls[0]![1]).toBe("moth-first-run");
  });
});

describe("Step count and the import lamp", () => {
  it("says which step of eight sits beside the dots on a desktop", async () => {
    const { dialog } = await openAt("usual", "evenings");
    expect(dialog.querySelector(".fr-step-of")).toHaveTextContent("Step 5 of 8");
  });

  it("while stores send games the lamp shows the real count and that covers come next", async () => {
    const { dialog } = await openAt("wall_reading", "evenings");
    const lamp = dialog.querySelector(".fr-lamp") as HTMLElement;
    expect(lamp).toHaveAttribute("data-state", "reading");
    expect(lamp.querySelector(".fr-lamp-num")).toHaveTextContent("60");
    expect(lamp).toHaveTextContent("60 games read from Steam, GOG and Epic");
    expect(lamp).toHaveTextContent("Still reading. Covers come next.");
    const bar = within(lamp).getByRole("progressbar", { name: "Import progress" });
    expect(bar).toHaveAttribute("aria-valuetext", "60 games read from Steam, GOG and Epic");
    expect(within(lamp).getByRole("status")).toHaveTextContent("Still reading. Covers come next.");
    expect(lamp).not.toHaveAttribute("role");
  });

  it("while covers are stored it counts them against the total and ticks the games read", async () => {
    const { dialog } = await openAt("wall_covers", "first_three");
    const lamp = dialog.querySelector(".fr-lamp") as HTMLElement;
    expect(lamp).toHaveAttribute("data-state", "covers");
    expect(lamp.querySelector(".fr-lamp-of")).toHaveTextContent("60");
    expect(lamp).toHaveTextContent(/\d+ \/ 60 covers stored/);
    expect(lamp.querySelector(".fr-lamp-line i")).not.toBeNull();
    expect(lamp).toHaveTextContent("60 games read from Steam, GOG and Epic");
  });

  it("a finished import that was never seen running shows no lamp", async () => {
    const { dialog } = await openAt("wall_done", "evenings");
    expect(dialog.querySelector(".fr-step-of")).toHaveTextContent("Step 5 of 8");
    expect(dialog.querySelector(".fr-lamp")).toBeNull();
  });

  it("a store that stopped answering gets Try again, which runs that store's import", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await openAt("store_failed", "evenings");
    const sync = vi.spyOn(api, "syncStore");
    const lamp = dialog.querySelector(".fr-lamp") as HTMLElement;
    expect(lamp).toHaveAttribute("data-state", "failed");
    expect(lamp).toHaveTextContent("Epic import stopped");
    await user.click(within(lamp).getByRole("button", { name: "Try again" }));
    expect(sync).toHaveBeenCalledWith("epic");
  });

  it("is never on the stores step, on Lighting (its own import bar) or on the reveal (its own swarm)", async () => {
    const stores = await openAt("wall_reading", "stores");
    expect(stores.dialog.querySelector(".fr-step-of")).toHaveTextContent("Step 4 of 8");
    expect(stores.dialog.querySelector(".fr-lamp")).toBeNull();
    stores.unmount();
    const lighting = await openAt("wall_reading", "lighting");
    expect(lighting.dialog.querySelector(".fr-ibar")).not.toBeNull();
    expect(lighting.dialog.querySelector(".fr-lamp")).toBeNull();
    lighting.unmount();
    const reveal = await openAt("wall_covers", "reveal");
    expect(reveal.dialog.querySelector(".fr-lamp")).toBeNull();
  });
});

describe("final states", () => {
  it("under reduced motion and the lite effects tier no first-run screen keeps a running animation", async () => {
    // @ts-expect-error node types are not part of the app build; vitest runs this file in node
    const { readFileSync } = (await import("node:fs")) as { readFileSync: (path: string, encoding: string) => string };
    const css = ["firstrun", "firstrun-b", "firstrun-c"].map((f) => readFileSync(`src/styles/${f}.css`, "utf8")).join("\n");
    expect(css).toMatch(/\[data-motion="reduce"\] \.fr-cv/);
    expect(css).toMatch(/\[data-perf="lite"\] \.fr-cv/);
    expect(css).toMatch(/\[data-motion="reduce"\] \.fr-rise/);
    expect(css).toMatch(/\[data-perf="lite"\] :is\(\.fr-rise/);
    const animated = [...css.matchAll(/(\.fr-[a-z-]+)[^{}]*\{[^}]*animation:\s*(?!none)/g)].flatMap((m) => (m[1] ? [m[1]] : []));
    for (const cls of new Set(animated)) expect(css, cls).toMatch(new RegExp(`(reduce|lite)[^{]*${cls.replace(".", "\\.")}`));
  });
});
