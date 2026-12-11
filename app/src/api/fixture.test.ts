import { describe, expect, it } from "vitest";
import { fixtureApi } from "./fixture";

describe("fixture api", () => {
  it("reorders Up next, renumbers positions and undoes it", async () => {
    const api = fixtureApi();
    const before = await api.getTonightView();
    const ids = before.up_next.items.map((i) => i.appid);
    const last = ids[ids.length - 1] ?? "";
    const moved = await api.queueMove(last, 0);
    expect(moved.view.up_next.items[0]?.appid).toBe(last);
    expect(moved.view.up_next.items.map((i) => i.position)).toEqual(ids.map((_, i) => i + 1));
    expect(moved.view.plan).toEqual(before.plan);
    await api.undo(moved.undo);
    expect((await api.getTonightView()).up_next.items.map((i) => i.appid)).toEqual(ids);
  });

  it("answers a move of a game outside Up next with no toast and no undo", async () => {
    const api = fixtureApi();
    const before = await api.getTonightView();
    const moved = await api.queueMove("not-in-the-queue", 0);
    expect(moved.toast).toBe("");
    expect(moved.undo).toBe("");
    expect(moved.view.up_next.items).toEqual(before.up_next.items);
  });

  it("removes and re-adds a game", async () => {
    const api = fixtureApi();
    const first = (await api.getTonightView()).up_next.items[0]?.appid ?? "";
    expect((await api.queueRemove(first)).view.up_next.items.some((i) => i.appid === first)).toBe(false);
    expect((await api.queueAdd(first)).view.up_next.items.at(-1)?.appid).toBe(first);
  });

  it("games at once and a deadline pick the matching generated scene", async () => {
    const api = fixtureApi();
    expect((await api.getTonightView()).plan.late_count).toBe(0);
    for (const n of [1, 3, 4]) expect((await api.setGamesAtOnce(n)).view.plan.lane_rows).toHaveLength(n);
    await api.setGamesAtOnce(2);
    expect((await api.setPlanDue("1205520", "2026-10-03")).view.plan.late_count).toBe(1);
    expect((await api.setGoalHours(20)).view.week.goal?.hours).toBe(20);
  });

  it("pause and stop move the hero between generated states", async () => {
    const api = fixtureApi();
    await api.livePause();
    expect((await api.getTonightView()).now.state).toBe("paused");
    await api.liveStop();
    expect((await api.getTonightView()).now.state).toBe("idle");
    expect((await api.getLiveStatus()).live).toBeNull();
  });

  it("stop and save hands back an undo token that picks the session back up, and nothing to undo when idle", async () => {
    const api = fixtureApi();
    expect((await api.getLiveStatus()).live).not.toBeNull();
    const stopped = await api.liveStop();
    expect(stopped.live).toBeNull();
    expect(stopped.undo).toEqual(expect.any(String));
    expect((await api.getTonightView()).now.state).toBe("idle");
    await api.undo(stopped.undo!);
    expect((await api.getLiveStatus()).live).not.toBeNull();
    expect((await api.getTonightView()).now.state).toBe("recording");
    await expect(api.undo(stopped.undo!)).rejects.toThrow(/too old/);
    await api.liveStop();
    expect((await api.liveStop()).undo).toBeNull();
  });

  it("stop and save keeps the recorded time, so the hero's hours never go down", async () => {
    const api = fixtureApi();
    const label = async () => (await api.getTonightView()).now.game?.played_label;
    const recording = await label();
    await api.liveStop();
    expect(await label()).toBe(recording?.replace("13 sessions", "14 sessions"));
  });

  it("remove session ends the recording the same way and hands back an undo", async () => {
    const api = fixtureApi();
    const removed = await api.liveDiscard();
    expect(removed.live).toBeNull();
    await api.undo(removed.undo!);
    expect((await api.getLiveStatus()).live).not.toBeNull();
    await api.liveDiscard();
    expect((await api.liveDiscard()).undo).toBeNull();
  });

  it("flips reminder and alert flags", async () => {
    const api = fixtureApi();
    const view = await api.getTonightView();
    const day = view.week.tiles.find((t) => t.can_remind)?.date ?? "";
    const wish = view.radar.items[0]?.appid ?? "";
    expect((await api.setNightReminder(day, "1205520")).view.week.tiles.find((t) => t.date === day)?.reminder).toBe(true);
    expect((await api.setReleaseAlert(wish, true)).view.radar.items[0]?.alert).toBe(true);
  });

  it("a date set on Silksong's card shows the goal with its verdict, and clearing it takes the goal away", async () => {
    const api = fixtureApi();
    const set = await api.setGameDue("1030300", "2026-10-24");
    expect(set.card?.overview.plan?.goal.active?.verdict).toBe("On pace, about 1 week to spare.");
    expect(set.card?.overview.plan?.finish_by).toBe("2026-10-24");
    const cleared = await api.setGameDue("1030300", null);
    expect(cleared.card?.overview.plan?.goal.active).toBeNull();
    expect(cleared.card?.overview.plan?.finish_by).toBeNull();
  });

  it("points every Steam appid it knows at the store's CDN, and the share actions succeed", async () => {
    const api = fixtureApi();
    const urls = await api.getCoverUrls();
    expect(urls["1205520"]).toBe("https://cdn.cloudflare.steamstatic.com/steam/apps/1205520/library_600x900.jpg");
    expect((await api.saveShareImage(new Blob(), "x.png")).saved).toBe(true);
    await expect(api.copyShareImage(new Blob())).resolves.toBeUndefined();
  });

  it("a release picked as the goal shows on the card, and clearing it brings the choices back", async () => {
    history.replaceState(null, "", "/?cardScene=release-pick");
    try {
      const api = fixtureApi();
      const pentiment = "1205520";
      expect((await api.getGameCard(pentiment)).overview.plan?.release?.chosen).toBeNull();
      await api.setPlanDueRelease(pentiment, "2769570");
      const chosen = (await api.getGameCard(pentiment)).overview.plan?.release?.chosen;
      expect(chosen?.title).toBe("Before Fable");
      expect(chosen?.track?.late).toBe(false);
      await api.setPlanDueRelease(pentiment, null);
      expect((await api.getGameCard(pentiment)).overview.plan?.release?.chosen).toBeNull();
    } finally {
      history.replaceState(null, "", "/");
    }
  });
});
