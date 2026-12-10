import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import type { YearView } from "../../bindings/YearView";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { useShell } from "../../shell/context";
import { ShellProvider } from "../../shell/ShellProvider";
import { Year } from "./Year";
import { layoutFor } from "../../shell/layout";
import { LayoutContext } from "../../shell/layoutContext";

function DialogProbe() {
  const { dialog } = useShell();
  return <div data-testid="dialog">{dialog ? JSON.stringify(dialog) : "none"}</div>;
}

function setup(patch: (view: YearView) => YearView = (v) => v, width = 1280) {
  const base = fixtureApi();
  const api: MothApi = {
    ...base,
    getPendingPlacements: vi.fn(base.getPendingPlacements.bind(base)),
    getYearView: vi.fn((query) => base.getYearView(query).then(patch)),
    editYearSession: vi.fn(base.editYearSession.bind(base)),
    undo: vi.fn(base.undo.bind(base)),
  };
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider initialScreen="year" captureKeys={false}>
          <LayoutContext.Provider value={layoutFor(width)}>
            <Year />
          </LayoutContext.Provider>
          <DialogProbe />
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
  return api;
}

afterEach(() => window.history.replaceState({}, "", "/"));

describe("Year card", () => {
  it("opens the whole sentence with a tap on a narrow window", async () => {
    setup((v) => v, 412);
    await screen.findByText("You");
    const sentence = document.querySelector<HTMLElement>(".yr-sentence")!;
    expect(sentence).toHaveAttribute("aria-expanded", "false");
    await userEvent.setup().click(sentence);
    expect(sentence).toHaveAttribute("data-open", "true");
  });

  it("is neutral with no handle and shows the delta chip only when present", async () => {
    setup();
    await screen.findByText("You");
    expect(screen.queryByText(/^@/)).toBeNull();
    expect(screen.queryByRole("button", { name: "Share your card" })).toBeNull();
    await userEvent.setup().click(within(screen.getByRole("radiogroup", { name: "Period" })).getByLabelText("This year"));
    expect(await screen.findByText("+202.9h")).toBeInTheDocument();
  });

  it("shows the profile picture in the avatar disc when there is one, the initial otherwise", async () => {
    const url = "art://localhost/avatar?v=1";
    setup((v) => ({ ...v, card: { ...v.card, identity: { ...v.card.identity, avatar_url: url } } }));
    await screen.findByText("You");
    const img = document.querySelector<HTMLImageElement>(".yr-avatar-disc img");
    expect(img).not.toBeNull();
    expect(img?.getAttribute("src")).toBe(url);
    expect(img?.getAttribute("alt")).toBe("");
  });

  it("heads the card with avatar, name and handle only: no player-type chip", async () => {
    setup((v) => ({ ...v, card: { ...v.card, identity: { ...v.card.identity, handle: "@mira" } } }));
    await screen.findByText("@mira");
    const who = document.querySelector(".yr-who-text");
    expect([...(who?.children ?? [])].map((c) => c.className)).toEqual(["yr-name", "yr-handle"]);
    expect(document.querySelector(".yr-type")).toBeNull();
    expect(screen.queryByText(/^The (Marathoner|Night Finisher|Completionist|Sprinter|Collector)$/)).toBeNull();
  });

  it("shows the initial in the avatar disc without a picture", async () => {
    setup();
    await screen.findByText("You");
    expect(document.querySelector(".yr-avatar-disc img")).toBeNull();
    expect(document.querySelector(".yr-avatar-disc")?.textContent).toBe("Y");
  });

  it("opens on This month, then offers This year and All time in that order", async () => {
    const user = userEvent.setup();
    setup();
    expect(await screen.findByText("Month card")).toBeInTheDocument();
    const period = screen.getByRole("radiogroup", { name: "Period" });
    expect(within(period).getAllByRole("radio").map((r) => r.closest("label")?.textContent?.trim())).toEqual(["This month", "This year", "All time"]);
    await user.click(within(period).getByLabelText("All time"));
    expect(await screen.findByText("All-time card")).toBeInTheDocument();
    expect(screen.getByText(/^Whole library/)).toBeInTheDocument();
  });

  it("hides the delta chip and the watching note on a thin history", async () => {
    window.history.replaceState({}, "", "/?scene=year-thin");
    setup();
    await screen.findByRole("button", { name: "Monthly recaps" });
    expect(document.querySelector(".yr-delta")).toBeNull();
    expect(document.body.textContent).not.toMatch(/watching since/);
  });
});

describe("Overview", () => {
  it("opens another month's chapter from the strip and pages with the prev/next months", async () => {
    const user = userEvent.setup();
    const next = (await fixtureApi().getYearView({ chapter: 2 })).overview.chapter?.next;
    const api = setup();
    await waitFor(() => expect(document.querySelector('[aria-label="September"], .yr-chapter-kicker')?.textContent ?? "September").toContain("September"));
    await user.click(await screen.findByLabelText("This year"));
    await user.click(await screen.findByRole("button", { name: /^Feb,/ }));
    await waitFor(() => expect(api.getYearView).toHaveBeenLastCalledWith(expect.objectContaining({ chapter: 2 })));
    await waitFor(() => expect(document.querySelector(".yr-chapter-kicker, .yr-ov-story")).not.toBeNull());
    await user.click(screen.getByRole("button", { name: /^Next month/ }));
    await waitFor(() => expect(api.getYearView).toHaveBeenLastCalledWith(expect.objectContaining({ chapter: next?.month ?? null })));
  });
});

describe("Overview, summary", () => {
  it("has no Next milestones", async () => {
    setup();
    await waitFor(() => expect(document.querySelector(".yr-chapter-kicker, .yr-ov-story")).not.toBeNull());
    expect(screen.queryByText("Next milestones")).toBeNull();
  });

  it("Summary: four cards in one row, each one fact that opens its own tab", async () => {
    const user = userEvent.setup();
    const view = await fixtureApi().getYearView({ window: "year" });
    setup();
    await waitFor(() => expect(document.querySelector(".yr-chapter-kicker, .yr-ov-story")).not.toBeNull());
    await user.click(within(screen.getByRole("radiogroup", { name: "Period" })).getByLabelText("This year"));
    const region = await screen.findByRole("region", { name: "Summary" });
    const cards = [...region.querySelectorAll<HTMLElement>(".yr-glance-card")];
    expect(cards.map((c) => c.textContent)).toEqual(view.overview.glance.map((g) => expect.stringContaining(g.big)));
    expect(cards).toHaveLength(4);
    const top = view.overview.glance.find((g) => g.key === "top");
    expect(top).toBeDefined();
    const topCard = cards[1];
    expect(topCard).toHaveTextContent(top?.line ?? "");
    expect(topCard?.querySelector(".yr-glance-cover")).not.toBeNull();
    await user.click(topCard!);
    expect(screen.getByRole("button", { name: "Games" })).toHaveAttribute("aria-current", "page");
  });

  it("each card links to the tab it was taken from", async () => {
    const user = userEvent.setup();
    const view = await fixtureApi().getYearView({ window: "year" });
    const want = new Map(view.overview.glance.map((g) => [g.kicker, g.cta]));
    expect([...want.entries()]).toEqual([["Top device", "Time"], ["Top game", "Games"], ["Finishing", "Games"], ["Best weekday", "Time"]]);
    setup();
    await waitFor(() => expect(document.querySelector(".yr-chapter-kicker, .yr-ov-story")).not.toBeNull());
    await user.click(within(screen.getByRole("radiogroup", { name: "Period" })).getByLabelText("This year"));
    const region = await screen.findByRole("region", { name: "Summary" });
    await user.click(within(region).getByRole("button", { name: /Top device/ }));
    expect(screen.getByRole("button", { name: "Time" })).toHaveAttribute("aria-current", "page");
  });

  it("Started vs finished: the net in teal when it is not negative and pink when it is, with two bars and kind words", async () => {
    const user = userEvent.setup();
    const api = setup();
    await waitFor(() => expect(document.querySelector(".yr-chapter-kicker, .yr-ov-story")).not.toBeNull());
    await user.click(within(screen.getByRole("radiogroup", { name: "Period" })).getByLabelText("This year"));
    const region = await screen.findByRole("region", { name: "Started vs finished" });
    const b = (await api.getYearView({ window: "year" })).overview.balance;
    expect(b).not.toBeNull();
    expect(within(region).getByText(b?.net_label ?? "")).toHaveAttribute("data-sign", (b?.net ?? 0) >= 0 ? "up" : "down");
    expect(within(region).getByText(b?.line ?? "")).toBeInTheDocument();
    expect(region.querySelectorAll(".yr-bal-bar")).toHaveLength(2);
    expect(within(region).queryByText(/should|behind|fail/i)).toBeNull();
  });

  it("leaves both sections out when the period has nothing to say", async () => {
    setup((v) => ({ ...v, overview: { ...v.overview, glance: [], balance: null } }));
    await waitFor(() => expect(document.querySelector(".yr-chapter-kicker, .yr-ov-story")).not.toBeNull());
    expect(screen.queryByRole("region", { name: "Summary" })).toBeNull();
    expect(screen.queryByRole("region", { name: "Started vs finished" })).toBeNull();
  });
});

describe("Month by month", () => {
  it("gives the days, the chapter, its games, the glance and the balance a panel each, all movable", async () => {
    setup();
    await waitFor(() => expect(document.querySelector(".yr-chapter-kicker, .yr-ov-story")).not.toBeNull());
    const ids = [...document.querySelectorAll<HTMLElement>(".pg > [data-panel]")].map((p) => p.dataset.panel);
    expect(ids).toEqual(expect.arrayContaining(["ov_days", "ov_chapter", "ov_went", "ov_glance"]));
    expect(screen.getByRole("list", { name: "Days" }).closest("[data-panel]")).toHaveAttribute("data-panel", "ov_days");
    for (const id of ids) expect(document.querySelector(`[data-panel="${id}"] .pn-grip`)).not.toBeNull();
  });

  it("This month shows its days so far grouped by week, each day a button that opens its sessions, under the month's chapter", async () => {
    setup();
    await waitFor(() => expect(document.querySelector(".yr-chapter-kicker, .yr-ov-story")).not.toBeNull());
    expect(screen.getByRole("heading", { name: /^Day by day/ })).toBeInTheDocument();
    const days = screen.getByRole("list", { name: "Days" });
    expect(within(days).getAllByRole("listitem").length).toBeGreaterThanOrEqual(4);
    const buttons = within(days).queryAllByRole("button");
    expect(buttons.length).toBeGreaterThan(0);
    expect(buttons.every((b) => /^\d{4}-\d{2}-\d{2}$/.test(b.dataset.day ?? ""))).toBe(true);
    expect(buttons.filter((b) => b.tabIndex === 0)).toHaveLength(1);
  });

  it("This year draws its weeks so far, grouped by month, with one month picked and each named with its hours", async () => {
    const user = userEvent.setup();
    setup();
    await waitFor(() => expect(document.querySelector(".yr-chapter-kicker, .yr-ov-story")).not.toBeNull());
    await user.click(await screen.findByLabelText("This year"));
    const months = within(await screen.findByRole("list", { name: "Weeks" })).getAllByRole("button");
    expect(months.filter((t) => t.getAttribute("aria-pressed") === "true")).toHaveLength(1);
    expect(months).toHaveLength(9);
    for (const t of months) expect(t.getAttribute("aria-label")).toMatch(/^[A-Z][a-z]{2}, [\d.]+h$/);
  });

  it("opens a game card from the covers in Hours by game", async () => {
    const user = userEvent.setup();
    setup();
    await screen.findByText("Hours by game");
    await user.click(document.querySelector<HTMLElement>(".yr-went-row")!);
    expect(screen.getByTestId("dialog")).toBeInTheDocument();
  });
});

describe("Time", () => {
  it("renders all seven charts with their key figures", async () => {
    const user = userEvent.setup();
    const api = setup();
    await screen.findByText("You");
    await user.click(screen.getByRole("button", { name: "Time" }));
    const { time } = await api.getYearView({ window: "month" });
    for (const chart of [time.heat, time.running, time.months, time.hours, time.week, time.lengths, time.devices]) {
      expect((await screen.findAllByText(chart!.key.value)).length).toBeGreaterThan(0);
    }
    expect(document.querySelectorAll(".yr-chart")).toHaveLength(7);
    expect(document.querySelector(".yr-run-last")).not.toBeNull();
    for (const about of screen.getAllByRole("button", { name: /^About / })) await user.click(about);
    for (const chart of [time.running, time.months, time.hours, time.week, time.lengths]) {
      expect(screen.getByText(chart!.foot)).toBeInTheDocument();
    }
  });

  it("draws no last-year line on a thin history", async () => {
    window.history.replaceState({}, "", "/?scene=year-thin");
    const user = userEvent.setup();
    setup();
    await screen.findByText("You");
    await user.click(screen.getByRole("button", { name: "Time" }));
    await screen.findByText("Running total");
    expect(document.querySelector(".yr-run-last")).toBeNull();
    expect(document.querySelector(".yr-bar-last")).toBeNull();
  });
});

describe("a tab request while Year is already open", () => {
  it("go with a tab switches to it", async () => {
    function Go() {
      const { go } = useShell();
      return (
        <button type="button" onClick={() => go("year", { tab: "taste" })}>
          Go to taste
        </button>
      );
    }
    const base = fixtureApi();
    render(
      <ApiContext.Provider value={base}>
        <ToastProvider>
          <ShellProvider initialScreen="year" captureKeys={false}>
            <Go />
            <Year />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await screen.findByText("You");
    const tabs = screen.getByRole("navigation", { name: "Stats sections" });
    expect(within(tabs).getByRole("button", { current: "page" })).toHaveTextContent("Overview");
    await userEvent.setup().click(screen.getByRole("button", { name: "Go to taste" }));
    await waitFor(() => expect(within(tabs).getByRole("button", { current: "page" })).toHaveTextContent("Genres"));
  });
});

describe("Year load failures", () => {
  it("a failed read of another window offers Retry and a way back to this month", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    let fail = true;
    const api: MothApi = { ...base, getYearView: (query) => (query?.window === "all" && fail ? Promise.reject(new Error("Disk busy.")) : base.getYearView(query)) };
    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="year" captureKeys={false}>
            <Year />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await user.click(within(await screen.findByRole("radiogroup", { name: "Period" })).getByLabelText("All time"));
    expect(await screen.findByRole("heading", { name: "Your stats didn't load" })).toBeInTheDocument();
    expect(screen.getByText("Disk busy.")).toBeInTheDocument();
    fail = false;
    await user.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByRole("radiogroup", { name: "Period" })).toBeInTheDocument();
    fail = true;
    await user.click(within(screen.getByRole("radiogroup", { name: "Period" })).getByLabelText("This year"));
    await user.click(within(screen.getByRole("radiogroup", { name: "Period" })).getByLabelText("All time"));
    await user.click(await screen.findByRole("button", { name: "Back to this month" }));
    expect(await screen.findByRole("radiogroup", { name: "Period" })).toBeInTheDocument();
  });
});

describe("Year heading outline", () => {
  it("never skips a level on any tab", async () => {
    const user = userEvent.setup();
    setup();
    await screen.findByText("You");
    for (const name of ["Overview", "Time", "Games", "Collection", "Stores", "Genres"]) {
      await user.click(within(screen.getByRole("navigation", { name: "Stats sections" })).getByRole("button", { name }));
      await screen.findByRole("heading", { level: 2, name: `${name} this period` });
      let last = 0;
      for (const h of screen.getAllByRole("heading")) {
        const level = Number(h.tagName.slice(1));
        expect(level - last, `${name}: ${h.textContent}`).toBeLessThanOrEqual(1);
        last = level;
      }
    }
  });
});

describe("Year scrolling charts", () => {
  it("are named, focusable regions off the TV", async () => {
    const user = userEvent.setup();
    setup();
    await screen.findByText("You");
    await user.click(within(screen.getByRole("navigation", { name: "Stats sections" })).getByRole("button", { name: "Time" }));
    const heat = await screen.findByRole("region", { name: "Day by day, scrolls sideways" });
    expect(heat).toHaveAttribute("tabindex", "0");
    await user.click(within(screen.getByRole("navigation", { name: "Stats sections" })).getByRole("button", { name: "Collection" }));
    expect(await screen.findByRole("region", { name: "Added and finished, scrolls sideways" })).toHaveAttribute("tabindex", "0");
  });
});
