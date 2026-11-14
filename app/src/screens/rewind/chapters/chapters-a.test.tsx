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
  vi.useRealTimers();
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

describe("chapters 1-5", () => {
  it("Your year: kicker, hours, unit line and four stats, with no scroll cue", () => {
    const c = chapter("opening");
    const { container } = show(c);
    expect(screen.getByText(c.kicker)).toBeInTheDocument();
    expect(screen.getByText("552h")).toBeInTheDocument();
    expect(screen.getByText("hours of play, Mira.")).toBeInTheDocument();
    expect(container.querySelectorAll(".rwa-stat")).toHaveLength(4);
    expect(screen.queryByRole("button")).toBeNull();
    expect(container.textContent).not.toContain("!");
  });

  it("Your number one: name, counted hours, share and the sticker", () => {
    const { container } = show(chapter("number_one"));
    expect(screen.getByRole("heading", { name: "Hades" })).toBeInTheDocument();
    expect(screen.getByText("85.3h")).toBeInTheDocument();
    expect(screen.getByText("15% of your year")).toBeInTheDocument();
    expect(screen.getByText("#1")).toHaveClass("rv-sticker");
    expect(container.textContent).not.toContain("!");
  });

  it("Top three: three ranks, the line, one swarm at most", () => {
    const { container } = show(chapter("podium"));
    expect(screen.getAllByRole("listitem")).toHaveLength(3);
    expect(screen.getByText("205.2 hours between them. That's 37%")).toBeInTheDocument();
    expect(swarms(container)).toBeLessThanOrEqual(1);
    expect(container.textContent).not.toContain("!");
  });

  it("Month by month: one column per card, the best one marked", () => {
    const c = chapter("months");
    const { container } = show(c);
    if (c.body.kind !== "months") throw new Error("kind");
    expect(container.querySelectorAll(".rwa-mo-cell")).toHaveLength(c.body.cards.length);
    expect(container.querySelectorAll('[data-best="true"]')).toHaveLength(1);
    expect(swarms(container)).toBeLessThanOrEqual(1);
  });

  it("Month by month: a month with no cover shows a flat tile, and few months still render", () => {
    const c = chapter("months");
    if (c.body.kind !== "months") throw new Error("kind");
    const cards = c.body.cards.slice(0, 2).map((x, i) => ({ ...x, cover: i ? null : x.cover, best: i === 0 }));
    const { container } = show({ ...c, body: { ...c.body, cards } });
    expect(container.querySelectorAll(".rwa-mo-cell")).toHaveLength(2);
    expect(container.querySelector(".rwa-mo-flat")).not.toBeNull();
  });

  it("Biggest night: date, span, the sessions in order and a labelled track", () => {
    const c = chapter("night");
    const { container } = show(c);
    if (c.body.kind !== "night") throw new Error("kind");
    expect(screen.getByText("19 Jun")).toBeInTheDocument();
    expect(screen.getByText(`${c.body.duration_label} · ${c.body.span_label}`)).toBeInTheDocument();
    expect(screen.getByRole("list", { name: /6h 51m/ })).toBeInTheDocument();
    const names = Array.from(container.querySelectorAll(".rwa-tl-name")).map((n) => n.textContent);
    expect(names).toEqual(c.body.sessions.map((s) => s.cover.name));
    expect(container.textContent).not.toContain("!");
    expect(swarms(container)).toBeLessThanOrEqual(1);
  });

  it("Biggest night: no sessions means no timeline", () => {
    const c = chapter("night");
    if (c.body.kind !== "night") throw new Error("kind");
    const { container } = show({ ...c, body: { ...c.body, sessions: [] } });
    expect(container.querySelector(".rwa-tl")).toBeNull();
  });

  it("long names stay in their boxes through ellipsis classes, not overflow", () => {
    const c = chapter("number_one");
    if (c.body.kind !== "number_one") throw new Error("kind");
    const long = "A".repeat(120);
    show({ ...c, body: { ...c.body, game: { ...c.body.game, name: long } } });
    expect(screen.getByRole("heading", { name: long })).toHaveClass("rwa-one-name");
  });
});

describe("reduced motion", () => {
  it("sits in the final state with no swarm and no running entrance", () => {
    document.documentElement.dataset.motion = "reduce";
    for (const kind of ["opening", "number_one", "podium", "months", "night"]) {
      const { container, unmount } = show(chapter(kind));
      expect(swarms(container)).toBe(0);
      expect(container.querySelector('[class*="rv-"]')).toBeNull();
      expect(container.querySelectorAll(".rv[data-still]").length).toBeGreaterThan(0);
      unmount();
    }
    show(chapter("opening"));
    expect(screen.getByText("552")).toBeInTheDocument();
  });
});
