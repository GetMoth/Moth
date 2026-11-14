import { fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fixtureApi } from "../../../api/fixture";
import type { RewindChapter } from "../../../bindings/RewindChapter";
import type { RewindView } from "../../../bindings/RewindView";
import { ShellContext, type ShellApi } from "../../../shell/context";
import { RewindActionsContext } from "../actions";
import { ChapterContent } from "../ChapterContent";

let view: RewindView;
let thin: RewindView;
const go = vi.fn();
const closeRewind = vi.fn();
const actions = { replay: vi.fn(), next: vi.fn(), support: vi.fn(), replayKey: 0 };

beforeEach(async () => {
  view = await fixtureApi().getRewindView({ kind: "year", year: 2026 });
  history.replaceState(null, "", "/?scene=rewind-thin");
  thin = await fixtureApi().getRewindView({ kind: "year", year: 2026 });
  history.replaceState(null, "", "/");
});

afterEach(() => {
  delete document.documentElement.dataset.motion;
  delete document.documentElement.dataset.perf;
  vi.clearAllMocks();
});

const chapter = (kind: string, from: RewindView = view) => from.chapters.find((c) => c.body.kind === kind)!;

function show(c: RewindChapter, v: RewindView = view) {
  const shell = { go, closeRewind } as unknown as ShellApi;
  const wrap = (children: ReactNode) => (
    <ShellContext.Provider value={shell}>
      <RewindActionsContext.Provider value={actions}>{children}</RewindActionsContext.Provider>
    </ShellContext.Provider>
  );
  return render(wrap(<ChapterContent view={v} chapter={c} />));
}

const hosts = (root: HTMLElement) => root.querySelectorAll(".rwa-host").length;
const dotForms = (root: HTMLElement) => root.querySelectorAll("canvas[data-fx='dotform']").length;
const noBang = (root: HTMLElement) => expect(root.textContent).not.toContain("!");

describe("Moments", () => {
  it("one lit count with moths behind it, then every moment in order", () => {
    const c = chapter("moments");
    if (c.body.kind !== "moments") throw new Error("kind");
    const { container } = show(c);
    expect(container.querySelectorAll(".rwc-mo-item")).toHaveLength(c.body.items.length);
    expect(screen.getByText(c.body.items[0]!.text)).toBeInTheDocument();
    expect(screen.getByText(c.body.items[0]!.date_label)).toBeInTheDocument();
    expect(screen.getByText(c.headline)).toBeInTheDocument();
    expect(container.querySelector(".rwc-mo-list .rwa-host")).toBeNull();
    expect(hosts(container)).toBe(1);
    noBang(container);
  });

  it("no moments means no number and no moths", () => {
    const c = chapter("moments");
    if (c.body.kind !== "moments") throw new Error("kind");
    const { container } = show({ ...c, body: { ...c.body, items: [] } });
    expect(container.querySelector(".rwc-hero")).toBeNull();
    expect(hosts(container)).toBe(0);
  });
});

describe("Achievements", () => {
  it("the unlocked count leads, every game keeps its tally, line and bar", () => {
    const c = chapter("achievements");
    if (c.body.kind !== "achievements") throw new Error("kind");
    const { container } = show(c);
    expect(screen.getByRole("heading", { name: c.headline })).toBeInTheDocument();
    expect(container.querySelectorAll(".rwc-ach-row")).toHaveLength(c.body.games.length);
    expect(screen.getByText(`${c.body.games[0]!.tally} · ${c.body.games[0]!.line}`)).toBeInTheDocument();
    expect(screen.getByText(c.body.line)).toBeInTheDocument();
    expect(container.querySelectorAll('.rwc-ach-row[data-perfect="true"]')).toHaveLength(c.body.perfect);
    expect(hosts(container)).toBe(1);
    noBang(container);
  });

  it("a headline that does not start with a number is shown as written", () => {
    const c = chapter("achievements");
    const { container } = show({ ...c, headline: "Quiet year" });
    expect(container.querySelector(".rwc-hero")?.textContent).toBe("Quiet");
  });
});

describe("Year on year", () => {
  it("leads with the teal figure and moths; last year is an outline above this year's lit bar", () => {
    const c = chapter("year_on_year");
    if (c.body.kind !== "year_on_year") throw new Error("kind");
    const { container } = show(c);
    expect(container.querySelector(".rwc-yoy-big")).toHaveTextContent(c.body.big);
    expect(screen.getByText(c.body.line)).toBeInTheDocument();
    expect(container.querySelector(".rwc-yoy")).toHaveAttribute("data-negative", "false");
    expect(container.querySelectorAll(".rwc-yoy-row")).toHaveLength(c.body.rows.length);
    expect(container.querySelectorAll(".rwc-yoy-out")).toHaveLength(c.body.rows.length);
    expect(container.querySelectorAll(".rwc-yoy-lit.rv-growX")).toHaveLength(c.body.rows.length);
    expect(container.querySelectorAll('.rwc-yoy-row[data-down="true"]')).toHaveLength(c.body.rows.filter((r) => r.down).length);
    expect(hosts(container)).toBe(1);
    noBang(container);
  });

  it("a drop is drawn in cream, never red, with the figure cream too", () => {
    const c = chapter("year_on_year");
    if (c.body.kind !== "year_on_year") throw new Error("kind");
    const rows = c.body.rows.map((r, i) => (i === 0 ? { ...r, down: true, this_fraction: 0.6, last_fraction: 1 } : r));
    const { container } = show({ ...c, body: { ...c.body, negative: true, big: "-2", rows } });
    expect(container.querySelector(".rwc-yoy")).toHaveAttribute("data-negative", "true");
    const row = container.querySelector('.rwc-yoy-row[data-down="true"]') as HTMLElement;
    expect(row.style.getPropertyValue("--c")).toBe("var(--k-fff1d6, #fff1d6)");
    expect(row.querySelector<HTMLElement>(".rwc-yoy-lit")!.style.width).toBe("60%");
    expect(container.querySelector(".rwc-yoy-big")).not.toBeNull();
  });
});

describe("All time", () => {
  it("the total in the wing gradient, one Before Moth block, a segment per year, this year lit", () => {
    const c = chapter("all_time");
    if (c.body.kind !== "all_time") throw new Error("kind");
    const { container } = show(c);
    expect(screen.getByRole("heading", { name: c.body.total_label })).toBeInTheDocument();
    expect(container.querySelector(".rwc-hero")).toHaveClass("rwa-wing");
    expect(screen.getByText(c.body.line)).toBeInTheDocument();
    expect(container.querySelectorAll('.rwc-at-seg[data-before="true"]')).toHaveLength(1);
    expect(container.querySelectorAll(".rwc-at-seg")).toHaveLength(1 + c.body.years.length);
    expect(container.querySelectorAll('.rwc-at-seg[data-current="true"]')).toHaveLength(1);
    expect(container.querySelector(".rwc-at-bar")).toHaveAttribute("aria-label", expect.stringContaining("Before Moth"));
    expect(hosts(container)).toBe(1);
    noBang(container);
  });

  it("the tiles: library with joined and added, finished by year, most played with its before-Moth hours", () => {
    const c = chapter("all_time");
    if (c.body.kind !== "all_time") throw new Error("kind");
    const { container } = show(c);
    expect(container.querySelectorAll(".rwc-tile")).toHaveLength(3);
    expect(screen.getByText(`${c.body.library_at_join} when you joined, ${c.body.added_since} added since`)).toBeInTheDocument();
    expect(screen.getByText(`${c.body.finished_total} this year`)).toBeInTheDocument();
    expect(screen.getByText(c.body.most_played!.cover.name)).toBeInTheDocument();
    expect(screen.getByText(`${c.body.most_played!.before_label} of it before Moth`)).toBeInTheDocument();
  });

  it("without a join count, a before block, finishes or a most-played game, those parts are simply absent", () => {
    const c = chapter("all_time");
    if (c.body.kind !== "all_time") throw new Error("kind");
    const body = { ...c.body, library_at_join: null, added_since: null, before_label: null, before_hours: 0, with_moth_label: null, provenance_note: null, finished_total: 0, finished_by_year: [], most_played: null };
    const { container } = show({ ...c, body });
    expect(container.querySelectorAll(".rwc-tile")).toHaveLength(1);
    expect(container.querySelector(".rwc-tile-s")).toBeNull();
    expect(container.querySelectorAll('.rwc-at-seg[data-before="true"]')).toHaveLength(0);
    expect(container.querySelectorAll(".rwc-at-seg")).toHaveLength(c.body.years.length);
    expect(container.textContent).not.toContain("before Moth");
  });

  it("a year of only Before Moth hours is a single rounded block, and a missing library hides its tile", () => {
    const c = chapter("all_time");
    if (c.body.kind !== "all_time") throw new Error("kind");
    const body = { ...c.body, years: [], library: null };
    const { container } = show({ ...c, body });
    expect(container.querySelectorAll(".rwc-at-seg")).toHaveLength(1);
    expect(container.textContent).not.toContain("Your library");
  });
});

describe("Titles", () => {
  it("one title leads lit with its figure and cover; the rest sit in a quiet list with no glow", () => {
    const c = chapter("titles");
    if (c.body.kind !== "titles") throw new Error("kind");
    const { container } = show(c);
    expect(screen.getByRole("heading", { name: c.body.lead.name })).toBeInTheDocument();
    expect(screen.getByText(c.body.lead.figure!)).toBeInTheDocument();
    expect(container.querySelectorAll(".rwc-ti-cover")).toHaveLength(1);
    expect(hosts(container)).toBe(1);
    expect(container.querySelector(".rwc-ti-list .rwa-host, .rwc-ti-list canvas")).toBeNull();
    const rows = container.querySelectorAll(".rwc-ti-row");
    expect(rows).toHaveLength(Math.min(5, c.body.list.length));
    noBang(container);
  });

  it("lists at most five", () => {
    const c = chapter("titles");
    if (c.body.kind !== "titles") throw new Error("kind");
    const first = c.body.list[0]!;
    const many = Array.from({ length: 8 }, (_, i) => ({ ...first, key: `k${i}` }));
    const { container } = show({ ...c, body: { ...c.body, list: many } });
    expect(container.querySelectorAll(".rwc-ti-row")).toHaveLength(5);
  });

  it("one title alone has no list; a lead without a cover or figure lights its icon disc", () => {
    const c = chapter("titles");
    if (c.body.kind !== "titles") throw new Error("kind");
    const lead = { ...c.body.lead, cover: null, figure: null, name: "N".repeat(90) };
    const { container } = show({ ...c, body: { kind: "titles", lead, list: [], count_label: "1 of 1" } });
    expect(container.querySelector(".rwc-ti-list")).toBeNull();
    expect(container.querySelector(".rwc-ti-disc")).not.toBeNull();
    expect(container.querySelector(".rwc-ti-figure")).toBeNull();
    expect(hosts(container)).toBe(1);
  });
});

describe("Filled data fields", () => {
  it("year on year shows each delta chip and the credits line; a missing line falls back", () => {
    const c = chapter("year_on_year");
    if (c.body.kind !== "year_on_year") throw new Error("kind");
    const { container } = show(c);
    const chips = container.querySelectorAll(".rwc-yoy-delta");
    expect(chips).toHaveLength(c.body.rows.filter((r) => r.delta_label !== null).length);
    expect(chips[0]).toHaveTextContent(c.body.rows[0]!.delta_label!);
    expect(screen.getByText(c.body.sub_line!)).toBeInTheDocument();
    const none = show({ ...c, body: { ...c.body, sub_line: null, rows: c.body.rows.map((r) => ({ ...r, delta_label: null })) } });
    expect(none.container.querySelectorAll(".rwc-yoy-delta")).toHaveLength(0);
    expect(none.container.textContent).toContain("over the same days");
  });

  it("all time names the join day in the kicker, the With Moth total and where the earlier hours came from", () => {
    const c = chapter("all_time");
    if (c.body.kind !== "all_time") throw new Error("kind");
    const { container } = show(c);
    expect(container.querySelector(".rwa-kick")).toHaveTextContent(c.body.joined_label!);
    expect(container.querySelectorAll(".rwc-at-with")).toHaveLength(1);
    expect(screen.getByText(`${c.body.with_moth_label} with Moth`)).toBeInTheDocument();
    expect(container.querySelectorAll('.rwc-at-seg[data-before="true"]')).toHaveLength(1);
    expect(screen.getByText(c.body.provenance_note!)).toBeInTheDocument();
    const bare = show({ ...c, body: { ...c.body, joined_label: null, with_moth_label: null, provenance_note: null } });
    expect(bare.container.querySelector(".rwa-kick")).toHaveTextContent(/^All time$/);
    expect(bare.container.querySelector(".rwc-at-with")).toBeNull();
    expect(bare.container.querySelector(".rwc-at-prov")).toBeNull();
  });

  it("titles read 'Your titles', the count and the category above the lead", () => {
    const c = chapter("titles");
    if (c.body.kind !== "titles") throw new Error("kind");
    const { container } = show(c);
    expect(container.querySelector(".rwa-kick")).toHaveTextContent(`Your titles · ${c.body.count_label} · ${c.body.lead.category}`);
  });

  it("moments announce their own count and the end says see you next year", () => {
    const m = chapter("moments");
    if (m.body.kind !== "moments") throw new Error("kind");
    const first = show(m);
    expect(first.container.querySelector(".rwa-sr")).toHaveTextContent(m.body.count_label);
    const e = chapter("end");
    if (e.body.kind !== "end") throw new Error("kind");
    const last = show(e);
    expect(last.container.querySelector(".rwc-end-farewell")).toHaveTextContent(e.body.farewell);
    expect(e.body.farewell).toMatch(/^See you in \d{4}\.$/);
  });
});

describe("What's coming up", () => {
  it("the nearest finish is lit with the only moths, and the button opens Tonight", () => {
    const c = chapter("up_next");
    if (c.body.kind !== "up_next") throw new Error("kind");
    const { container } = show(c);
    expect(container.querySelectorAll(".rwc-un-item")).toHaveLength(c.body.items.length);
    const lit = container.querySelectorAll('.rwc-un-item[data-nearest="true"]');
    expect(lit).toHaveLength(1);
    expect(lit[0]!.querySelector(".rwa-host")).not.toBeNull();
    expect(hosts(container)).toBe(1);
    expect(screen.getByText(c.body.items[0]!.hours_left_label!)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: c.body.cta }));
    expect(closeRewind).toHaveBeenCalledTimes(1);
    expect(go).toHaveBeenCalledWith("tonight");
    noBang(container);
  });

  it("a game with no length says Estimating, and no nearest means no moths", () => {
    const c = chapter("up_next");
    if (c.body.kind !== "up_next") throw new Error("kind");
    const items = c.body.items.map((x, i) => (i === 0 ? { ...x, hours_left_label: null, est_date_label: null, nearest: false } : { ...x, nearest: false }));
    const { container } = show({ ...c, body: { ...c.body, items } });
    expect(screen.getAllByText("Estimating…")).toHaveLength(1);
    expect(hosts(container)).toBe(0);
  });

  it("a game with a length but no date shows the length alone", () => {
    const c = chapter("up_next");
    if (c.body.kind !== "up_next") throw new Error("kind");
    const items = [{ ...c.body.items[0]!, est_date_label: null }];
    const { container } = show({ ...c, body: { ...c.body, items } });
    expect(screen.getByText(items[0]!.hours_left_label!)).toBeInTheDocument();
    expect(container.textContent).not.toContain("Estimating");
  });

  it("the thin year still renders its list and button", () => {
    const c = chapter("up_next", thin);
    const { container } = show(c, thin);
    expect(container.querySelectorAll(".rwc-un-item").length).toBeGreaterThan(0);
    expect(screen.getByRole("button", { name: /Open Tonight/ })).toBeInTheDocument();
  });
});

describe("The end", () => {
  it("assembles the mark with one DotForm, no swarm, the wordmark, tagline and both buttons", () => {
    const c = chapter("end");
    if (c.body.kind !== "end") throw new Error("kind");
    const { container } = show(c);
    expect(dotForms(container)).toBe(1);
    expect(hosts(container)).toBe(0);
    expect(screen.getByText("moth")).toBeInTheDocument();
    expect(screen.getByText(c.body.tagline)).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: c.headline })).toBeInTheDocument();
    expect(container.querySelectorAll(".rwc-end-cover").length).toBe(40);
    noBang(container);
  });

  it("Watch again restarts through the player and Back closes Rewind", () => {
    const c = chapter("end");
    if (c.body.kind !== "end") throw new Error("kind");
    show(c);
    fireEvent.click(screen.getByRole("button", { name: c.body.watch_again }));
    expect(actions.replay).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole("button", { name: c.body.back }));
    expect(closeRewind).toHaveBeenCalledTimes(1);
  });

  it("still renders when the effects tier is lite, and with no covers", () => {
    document.documentElement.dataset.perf = "lite";
    const c = chapter("end");
    if (c.body.kind !== "end") throw new Error("kind");
    const { container } = show({ ...c, body: { ...c.body, covers: [] } });
    expect(dotForms(container)).toBe(1);
    expect(container.querySelectorAll(".rwc-end-cover")).toHaveLength(0);
    expect(screen.getByText("moth")).toBeVisible();
  });
});
