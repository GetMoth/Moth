import { afterEach, describe, expect, it, vi } from "vitest";
import { fixtureApi } from "./fixture";

function withScene(scene: string | null) {
  vi.stubGlobal("location", { search: scene === null ? "" : `?firstrun=${scene}` });
  return fixtureApi();
}

afterEach(() => vi.unstubAllGlobals());

describe("fixture first run", () => {
  it("is never due without a scene and is due on any scene until finished", async () => {
    expect((await withScene(null).getShellPrefs()).first_run_due).toBe(false);
    const api = withScene("tiny");
    expect((await api.getShellPrefs()).first_run_due).toBe(true);
    await api.skipFirstRun();
    expect((await api.getShellPrefs()).first_run_due).toBe(false);
  });

  it("serves each case's view and the first-run words", async () => {
    const cases = { usual: "usual", huge: "huge", tiny: "tiny", no_hours: "no_hours", no_stores: "no_stores", store_failed: "store_failed", estimates_loading: "estimates_loading" } as const;
    for (const [scene, expected] of Object.entries(cases)) expect((await withScene(scene).getFirstRunView()).case).toBe(expected);
    const api = withScene("usual");
    expect((await api.getFirstRunView()).steps).toEqual(["hello", "profile", "steam_library", "stores", "evenings", "lighting", "reveal", "first_three"]);
    expect((await api.getFirstRunCopy()).landing_toast).toMatch(/^Queue and hours a week are ready/);
  });

  it("serves the v22 frames by scene and opens on the screen they belong to", async () => {
    const idle = withScene("sources_idle");
    expect((await idle.getFirstRunStep()).step).toBe(1);
    expect((await idle.getFirstRunView()).stores.tiles.map((t) => t.id)).toEqual(["steam", "epic", "gog"]);
    const other = withScene("sources_other_connected");
    expect((await other.getFirstRunStep()).step).toBe(2);
    expect((await other.getFirstRunView()).sources.tiles.map((t) => t.id)).toEqual(["itch", "xbox", "playstation", "nintendo"]);
  });

  it("connects Steam with a key only and refuses the profile name, the Steam window and the QR code, as the app does", async () => {
    const api = withScene("sources_idle");
    await expect(api.steamLoginStart()).rejects.toThrow("Moth doesn't sign in to your Steam account.");
    await expect(api.steamQrStart()).rejects.toThrow("Moth doesn't sign in to your Steam account.");
    await expect(api.steamLoginCancel()).resolves.toBeUndefined();
    expect((await api.getFirstRunView()).stores.tiles.find((t) => t.id === "steam")?.state).toBe("not_connected");
    await expect(api.steamConnectProfile("mira")).rejects.toThrow("Moth reads your library with a Steam Web API key and your SteamID.");
    expect((await api.getFirstRunView()).stores.tiles.find((t) => t.id === "steam")?.state).toBe("not_connected");
    const keyed = withScene("sources_idle");
    await keyed.setSteamCredentials("0123456789ABCDEF0123456789ABCDEF", "76561198000000000");
    expect((await keyed.getFirstRunView()).stores.tiles.find((t) => t.id === "steam")?.state).toBe("connected");
  });

  it("round-trips the resume step and refuses out-of-range input", async () => {
    const api = withScene("usual");
    expect(await api.getFirstRunStep()).toEqual({ step: 0, hours_set: false, finished: false });
    expect(await api.setFirstRunStep(2)).toMatchObject({ step: 2 });
    expect(await api.setFirstRunStep(8)).toMatchObject({ step: 8, hours_set: false });
    expect((await api.setFirstRunStep(3, { hoursPerWeek: 12, weekStart: "sunday" })).hours_set).toBe(true);
    expect(await api.setFirstRunStep(11)).toMatchObject({ step: 11 });
    await expect(api.setFirstRunStep(9)).rejects.toThrow();
    await expect(api.setFirstRunStep(10)).rejects.toThrow();
    await expect(api.setFirstRunStep(12)).rejects.toThrow();
    await expect(api.setFirstRunStep(3, { hoursPerWeek: 1 })).rejects.toThrow();
    expect((await api.getFirstRunView()).evenings.week.find((w) => w.on)?.value).toBe("sunday");
  });

  it("finishes with one undo that returns to first run, and refuses bad picks", async () => {
    const api = withScene("usual");
    await expect(api.finishFirstRun(["1", "2", "3", "4"], false, 8, "monday")).rejects.toThrow();
    await expect(api.finishFirstRun(["1"], false, 81, "monday")).rejects.toThrow();
    await expect(api.finishFirstRun([], true, 8, "monday")).rejects.toThrow();
    const done = await api.finishFirstRun(["1", "2"], true, 10, "sunday");
    expect(done.play?.timer).toBe(true);
    expect((await api.getShellPrefs()).first_run_due).toBe(false);
    await api.undo(done.undo);
    expect((await api.getShellPrefs()).first_run_due).toBe(true);
  });

  it("replay opens first run again on a finished scene", async () => {
    const api = withScene("usual");
    await api.skipFirstRun();
    await api.replaySetup();
    expect((await api.getShellPrefs()).first_run_due).toBe(true);
  });

  it("serves the Evenings screen for any hours in range", async () => {
    const api = withScene("usual");
    const e = await api.getFirstRunEvenings(12, "sunday");
    expect(e.stepper.hours).toBe(12);
    expect(e.week.find((w) => w.on)?.value).toBe("sunday");
    expect((await api.getFirstRunEvenings(2, "monday")).stepper.can_down).toBe(false);
    await expect(api.getFirstRunEvenings(81, "monday")).rejects.toThrow();
    await api.setFirstRunStep(3, { hoursPerWeek: 14 });
    expect((await api.getFirstRunView()).evenings.stepper.hours).toBe(14);
  });
});
