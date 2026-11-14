import { describe, expect, it } from "vitest";
import { fixtureApi } from "./fixture";

describe("year fixture", () => {
  it("serves the generated year and picks a scene by query", async () => {
    const api = fixtureApi();
    const year = await api.getYearView();
    expect(year.card.kicker).toBe("Your year card");
    expect(year.card.identity.handle).toBeNull();
    expect(year.card.delta).not.toBeNull();
    expect(year.overview.months).toHaveLength(12);
    expect(year.overview.months.filter((m) => !m.empty)).toHaveLength(9);
    expect((await api.getYearView({ chapter: 2 })).overview.chapter?.month).toBe(2);
    expect((await api.getYearView({ window: "month" })).card.kicker).toBe("Your month card");
    expect((await api.getYearView({ week: 1 })).sessions.week.title).toBe("Last week");
  });

  it("the all-time window shows one cell per year", async () => {
    const { overview } = await fixtureApi().getYearView({ window: "all" });
    expect(overview.lead).toBe("Pick a year to open its chapter.");
    expect(overview.months.map((m) => m.label)).toEqual(["2025", "2026"]);
    expect(overview.months.every((m) => m.year !== undefined && !m.empty)).toBe(true);
    expect(overview.chapter?.kicker).toBe("Chapter 2 · 2026");
  });

  it("every chart leads with a key figure", async () => {
    const { time } = await fixtureApi().getYearView();
    const keys = [time.heat, time.running, time.months, time.hours, time.week, time.lengths].map((c) => c?.key.value);
    expect(keys.every((k) => typeof k === "string" && k.length > 0)).toBe(true);
  });

  it("deleting a session removes its row and undo brings it back", async () => {
    const api = fixtureApi();
    const first = (await api.getYearView()).sessions.days[0]?.items[0];
    if (!first) throw new Error("the fixture week has no sessions");
    const changed = await api.editYearSession({ action: "delete", id: first.id });
    expect(changed.view.sessions.days.flatMap((d) => d.items).some((i) => i.id === first.id)).toBe(false);
    await api.undo(changed.undo);
    expect((await api.getYearView()).sessions.days.flatMap((d) => d.items).some((i) => i.id === first.id)).toBe(true);
  });
});
