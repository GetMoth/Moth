import { render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fixtureApi } from "../../../api/fixture";
import type { RewindChapter } from "../../../bindings/RewindChapter";
import type { RewindView } from "../../../bindings/RewindView";
import { RewindActionsContext } from "../actions";
import { ChapterContent } from "../ChapterContent";

let view: RewindView;

beforeEach(async () => {
  view = await fixtureApi().getRewindView({ kind: "year", year: 2026 });
});

afterEach(() => {
  delete document.documentElement.dataset.motion;
});

const actions = { replay: vi.fn(), next: vi.fn(), support: vi.fn(), replayKey: 0 };
const chapter = (kind: string) => view.chapters.find((c) => c.body.kind === kind)!;

function show(c: RewindChapter) {
  return render(
    <RewindActionsContext.Provider value={actions}>
      <ChapterContent view={view} chapter={c} />
    </RewindActionsContext.Provider>,
  );
}

const swarms = (root: HTMLElement) => root.querySelectorAll("canvas[aria-hidden]:not([data-fx])").length;

describe("Your rhythm", () => {
  it("24 hour bars with one amber peak, 7 day bars with one lavender best, the lines, no exclamation", () => {
    const c = chapter("rhythm");
    const { container } = show(c);
    expect(screen.getByText("22:00", { selector: "p" })).toBeInTheDocument();
    expect(container.querySelectorAll(".rwb-chart-hours .rwb-col")).toHaveLength(24);
    expect(container.querySelectorAll('.rwb-chart-hours [data-peak="true"]')).toHaveLength(1);
    expect(container.querySelectorAll(".rwb-chart-week .rwb-col")).toHaveLength(7);
    expect(container.querySelectorAll('.rwb-chart-week [data-best="true"]')).toHaveLength(1);
    expect(container.querySelectorAll(".rv-growY").length).toBe(31);
    expect(container.textContent).not.toContain("!");
    expect(swarms(container)).toBeLessThanOrEqual(1);
  });

  it("without a streak the second line is simply absent", () => {
    const c = chapter("rhythm");
    if (c.body.kind !== "rhythm") throw new Error("kind");
    const { container } = show({ ...c, body: { ...c.body, streak: null } });
    expect(container.querySelector(".rwb-rh-streak")).toBeNull();
  });
});

describe("Where you played", () => {
  it("a slice per device in its platform colour, the total once, the strip with games owned", () => {
    const c = chapter("devices");
    if (c.body.kind !== "devices") throw new Error("kind");
    const { container } = show(c);
    const paths = Array.from(container.querySelectorAll(".rwb-pie-svg path"));
    expect(paths).toHaveLength(c.body.rows.length);
    expect(paths.map((p) => (p as SVGElement).style.fill)).toEqual(["var(--brand-pc, #ffb347)", "rgb(201, 210, 227)"]);
    expect(container.querySelectorAll('path[data-lit="true"]')).toHaveLength(1);
    expect(paths[0]).toHaveAttribute("data-lit", "true");
    expect(container.querySelectorAll(".rwb-pie-svg path[stroke]")).toHaveLength(0);
    expect(screen.getAllByText("552h")).toHaveLength(1);
    expect(screen.getByText("Steam")).toBeInTheDocument();
    expect(screen.getByText("16 games")).toBeInTheDocument();
    expect(screen.getAllByText("1 game").length).toBeGreaterThan(0);
    expect(container.querySelectorAll(".rwb-store")).toHaveLength(c.body.store_strip.length);
    expect(container.textContent).not.toContain("!");
    expect(swarms(container)).toBeLessThanOrEqual(1);
  });

  it("hides the strip when the body omits it, and a store with no hours has no bar segment", () => {
    const c = chapter("devices");
    if (c.body.kind !== "devices") throw new Error("kind");
    const none = show({ ...c, body: { ...c.body, store_strip: [] } });
    expect(none.container.querySelector(".rwb-strip")).toBeNull();
    none.unmount();
    const strip = c.body.store_strip.map((s, i) => (i === 1 ? { ...s, hours: 0, hours_label: "0h" } : s));
    const { container } = show({ ...c, body: { ...c.body, store_strip: strip } });
    expect(container.querySelectorAll(".rwb-strip-seg")).toHaveLength(strip.length - 1);
    expect(container.querySelectorAll(".rwb-store")).toHaveLength(strip.length);
  });

  it("one device is a whole circle; a missing top game and long names still render", () => {
    const c = chapter("devices");
    if (c.body.kind !== "devices") throw new Error("kind");
    const row = { ...c.body.rows[0]!, name: "N".repeat(120), top_game: null };
    const { container } = show({ ...c, body: { ...c.body, rows: [row] } });
    expect(container.querySelectorAll(".rwb-pie-svg path")).toHaveLength(1);
    expect(container.querySelectorAll('path[data-lit="true"]')).toHaveLength(0);
    expect(container.querySelector(".rwb-dev-nocover")).not.toBeNull();
  });
});

describe("Your shelf", () => {
  it("two columns, three rows, the lit cell keeps the release labels as written", () => {
    const c = chapter("shelf");
    const { container } = show(c);
    expect(container.querySelectorAll(".rwb-cell")).toHaveLength(6);
    const lit = container.querySelectorAll('.rwb-cell[data-lit="true"]');
    expect(lit).toHaveLength(1);
    expect(lit[0]!.textContent).toContain("released 2020");
    expect(lit[0]!.textContent).toContain("released 2017");
    expect(container.textContent).not.toMatch(/bought/i);
    expect(container.textContent).not.toContain("!");
    expect(swarms(container)).toBeLessThanOrEqual(1);
  });

  it("no game appears twice", () => {
    const c = chapter("shelf");
    if (c.body.kind !== "shelf") throw new Error("kind");
    const ids = c.body.rows.flatMap((r) => [...r.added.covers, ...r.owned.covers].map((x) => x.cover.appid));
    expect(new Set(ids).size).toBe(ids.length);
  });

  it("a column with nothing added renders zeros and no covers", () => {
    const c = chapter("shelf");
    if (c.body.kind !== "shelf") throw new Error("kind");
    const rows = c.body.rows.map((r) => ({ ...r, added: { count: 0, covers: [], lit: false } }));
    const { container } = show({ ...c, body: { ...c.body, rows } });
    expect(container.querySelectorAll('.rwb-cell[data-empty="true"]').length).toBeGreaterThanOrEqual(3);
  });

  it("no lit cell means no lit marker", () => {
    const c = chapter("shelf");
    if (c.body.kind !== "shelf") throw new Error("kind");
    const rows = c.body.rows.map((r) => ({ ...r, owned: { ...r.owned, lit: false } }));
    const { container } = show({ ...c, body: { ...c.body, rows } });
    expect(container.querySelector('[data-lit="true"]')).toBeNull();
  });
});

describe("Finished", () => {
  it("the count, one card per finish in order with date and hours, the set-aside note", () => {
    const c = chapter("finished");
    if (c.body.kind !== "finished") throw new Error("kind");
    const { container } = show(c);
    expect(screen.getByText("games to the credits")).toBeInTheDocument();
    const dates = Array.from(container.querySelectorAll(".rwb-fn-date")).map((n) => n.textContent);
    expect(dates).toEqual(c.body.games.map((g) => g.date_label));
    expect(screen.getByText("85.3h")).toBeInTheDocument();
    expect(container.querySelectorAll('.rwb-fn-item[data-lit="true"]')).toHaveLength(1);
    expect(container.querySelectorAll(".rv-bigRise")).toHaveLength(c.body.games.length);
    expect(screen.getByText(c.body.note!)).toBeInTheDocument();
    expect(container.textContent).not.toContain("!");
    expect(swarms(container)).toBeLessThanOrEqual(1);
  });

  it("twelve finishes and no note", () => {
    const c = chapter("finished");
    if (c.body.kind !== "finished") throw new Error("kind");
    const body = c.body;
    const games = Array.from({ length: 12 }, (_, i) => ({ ...body.games[i % body.games.length]!, cover: { appid: `x${i}`, name: `Game ${i}` } }));
    const { container } = show({ ...c, body: { ...body, games, note: null } });
    expect(container.querySelectorAll(".rwb-fn-item")).toHaveLength(12);
    expect(container.querySelector(".rwb-fn-note")).toBeNull();
  });
});

describe("reduced motion", () => {
  it("sits in the final state with no swarm and no running entrance", () => {
    document.documentElement.dataset.motion = "reduce";
    for (const kind of ["rhythm", "devices", "shelf", "finished"]) {
      const { container, unmount } = show(chapter(kind));
      expect(swarms(container)).toBe(0);
      expect(container.querySelector('[class*="rv-"]')).toBeNull();
      expect(container.querySelectorAll(".rv[data-still]").length).toBeGreaterThan(0);
      unmount();
    }
  });
});
