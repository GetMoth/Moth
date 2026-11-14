import { describe, expect, it } from "vitest";
import { fixtureApi } from "./fixture";

describe("fixture settings", () => {
  it("serves all 16 stores, the share toggles and the sections in order", async () => {
    const view = await fixtureApi().getSettingsView();
    expect(view.stores.rows).toHaveLength(16);
    expect(view.groups.map((g) => g.title)).toEqual(["Tracking", "Display", "Your week", "Notifications", "Privacy"]);
    expect(view.nav.map((g) => g.id)).toEqual(["profile", "stores", "devices", "tracking", "display", "notifications", "privacy", "data", "help"]);
    expect(view.share.toggles).toHaveLength(6);
    expect(view.data.links.map((l) => l.id)).toEqual(["replay_setup"]);
  });

  it("flips a switch and undoes it", async () => {
    const api = fixtureApi();
    const change = await api.setSetting("notify_release_alerts", "off");
    const row = change.view.groups.flatMap((g) => g.rows).find((r) => r.key === "notify_release_alerts");
    expect(row?.options.find((o) => o.on)?.value).toBe("off");
    await api.undo(change.undo ?? "");
    const back = (await api.getSettingsView()).groups.flatMap((g) => g.rows).find((r) => r.key === "notify_release_alerts");
    expect(back?.options.find((o) => o.on)?.value).toBe("on");
  });

  it("serves the permission ask and the public page", async () => {
    const api = fixtureApi();
    expect((await api.getPermissionView({ kind: "settings" })).note).toMatch(/^At most one a day/);
    expect((await api.getPublicPageView()).address).toBe("moth.gg/mira.plays");
  });

  it("starts with setup done and replay clears it", async () => {
    const api = fixtureApi();
    expect((await api.getShellPrefs()).onboarding_done).toBe(true);
    await api.replaySetup();
    expect((await api.getShellPrefs()).onboarding_done).toBe(false);
  });

  it("keeps the button prompts pref and answers platform hints", async () => {
    const api = fixtureApi();
    expect((await api.getShellPrefs()).display.button_prompts).toBe("auto");
    await api.setSetting("button_prompts", "playstation");
    expect((await api.getShellPrefs()).display.button_prompts).toBe("playstation");
    expect(await api.getPlatformHints()).toEqual({ deck: false, game_mode: false, on_battery: null, phone: false });
  });
});
