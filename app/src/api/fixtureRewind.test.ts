import { describe, expect, it } from "vitest";
import { fixtureApi } from "./fixture";

describe("fixture rewind", () => {
  it("serves the generated year with every chapter in order", async () => {
    const view = await fixtureApi().getRewindView({ kind: "year", year: 2026 });
    expect(view.chapters.map((c) => c.id)).toEqual(Array.from({ length: 17 }, (_, i) => i + 1));
    expect(view.playable).toBe(true);
    expect(view.chapters.at(-1)?.body.kind).toBe("end");
    expect(view.chapters.at(-2)?.body.kind).toBe("share");
  });

  it("serves a month with its own title and no month-by-month, year-on-year or all-time chapter", async () => {
    const view = await fixtureApi().getRewindView({ kind: "month", year: 2026, month: 8 });
    expect(view.title).toBe("Monthly recap August 2026");
    expect(view.chapters.some((c) => c.id === 4 || c.id === 12 || c.id === 13)).toBe(false);
  });

  it("lists finished months and keeps a dismissed nudge away", async () => {
    const api = fixtureApi();
    expect((await api.getRewindMonths())[0]?.month).toBe(8);
    const [nudge] = await api.getRewindNudges();
    expect(nudge?.key).toBe("rewind:2026-08");
    await api.dismissRewindNudge(nudge?.key ?? "");
    expect(await api.getRewindNudges()).toEqual([]);
  });
});
