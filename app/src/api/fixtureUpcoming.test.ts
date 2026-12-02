import { describe, expect, it } from "vitest";
import { fixtureApi } from "./fixture";

describe("fixture getUpcomingReleases", () => {
  it("answers soonest first with the undated last, each DLC naming its base game", async () => {
    const rows = await fixtureApi().getUpcomingReleases();
    const dated = rows.filter((r) => r.release_date !== null);
    expect(dated.map((r) => r.release_date)).toEqual([...dated.map((r) => r.release_date)].sort());
    expect(rows.slice(dated.length).every((r) => r.release_date === null)).toBe(true);
    expect(rows.filter((r) => r.dlc).every((r) => r.base_appid !== null && r.base_name !== null)).toBe(true);
    rows.pop();
    expect((await fixtureApi().getUpcomingReleases()).length).toBe(rows.length + 1);
  });
});
