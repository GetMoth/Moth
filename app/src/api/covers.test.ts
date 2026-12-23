import { describe, expect, it, vi } from "vitest";
import { cachedCoverUrl, subscribeCoverUrls } from "../components/coverImage";
import { unavailableApi } from "./unavailable";
import { followCoverProgress, onCoverUrlsRefreshed, refreshCovers, startCovers } from "./covers";

describe("refreshCovers", () => {
  it("the newest response wins even when an older read answers last", async () => {
    const answers: Array<(m: Record<string, string>) => void> = [];
    const api = { ...unavailableApi, getCoverUrls: () => new Promise<Record<string, string>>((res) => answers.push(res)) };
    const first = refreshCovers(api);
    const second = refreshCovers(api);
    answers[1]!({ "1": "art://new" });
    await second;
    answers[0]!({ "1": "art://old" });
    await first;
    expect(cachedCoverUrl("1")).toBe("art://new");
  });

  it("a telling read overtaken by a quiet one still wakes the screens, once", async () => {
    const answers: Array<(m: Record<string, string>) => void> = [];
    const api = { ...unavailableApi, getCoverUrls: () => new Promise<Record<string, string>>((res) => answers.push(res)) };
    const screens = vi.fn();
    const off = onCoverUrlsRefreshed(screens);
    const telling = refreshCovers(api);
    const quiet = refreshCovers(api, false);
    answers[1]!({ "1": "art://new" });
    await quiet;
    expect(screens).not.toHaveBeenCalled();
    answers[0]!({ "1": "art://old" });
    await telling;
    expect(screens).toHaveBeenCalledOnce();
    expect(cachedCoverUrl("1")).toBe("art://new");
    const late = refreshCovers(api);
    const later = refreshCovers(api);
    answers[3]!({ "1": "art://new" });
    await later;
    answers[2]!({ "1": "art://old" });
    await late;
    expect(screens).toHaveBeenCalledTimes(2);
    off();
  });

  it("a failing read leaves the map as it was", async () => {
    const api = { ...unavailableApi, getCoverUrls: () => Promise.reject(new Error("down")) };
    await refreshCovers(api);
    expect(cachedCoverUrl("1")).toBe("art://new");
  });
});

describe("cover events", () => {
  it("a fill's progress refreshes the map quietly and only its follower hears it; the end of the fill wakes every screen", async () => {
    let progress: () => void = () => undefined;
    let changed: () => void = () => undefined;
    const getCoverUrls = vi.fn(() => Promise.resolve({ "7": "art://seven" }));
    const api = {
      ...unavailableApi,
      getCoverUrls,
      onCoversProgress: (cb: () => void) => ((progress = cb), () => undefined),
      onCoversChanged: (cb: () => void) => ((changed = cb), () => undefined),
    };
    const screens = vi.fn();
    const off = onCoverUrlsRefreshed(screens);
    const follower = vi.fn();
    const stopFollow = followCoverProgress(api, follower);
    await startCovers(api);
    screens.mockClear();
    getCoverUrls.mockClear();
    progress();
    await vi.waitFor(() => expect(follower).toHaveBeenCalledOnce());
    expect(getCoverUrls).toHaveBeenCalledOnce();
    expect(cachedCoverUrl("7")).toBe("art://seven");
    expect(screens).not.toHaveBeenCalled();
    changed();
    await vi.waitFor(() => expect(screens).toHaveBeenCalledOnce());
    expect(follower).toHaveBeenCalledOnce();
    stopFollow();
    off();
  });

  it("startCovers updates cover subscribers progressively on covers-progress without waking screen reloads", async () => {
    let progress: () => void = () => undefined;
    let map: Record<string, string> = {};
    const api = {
      ...unavailableApi,
      getCoverUrls: () => Promise.resolve(map),
      onCoversProgress: (cb: () => void) => ((progress = cb), () => undefined),
      onCoversChanged: () => () => undefined,
    };
    const screens = vi.fn();
    const tiles = vi.fn();
    const offScreens = onCoverUrlsRefreshed(screens);
    const offTiles = subscribeCoverUrls(tiles);
    await startCovers(api);
    screens.mockClear();
    tiles.mockClear();

    map = { "42": "art://localhost/42.jpg?v=1" };
    progress();
    await vi.waitFor(() => expect(tiles).toHaveBeenCalledOnce());
    expect(cachedCoverUrl("42")).toBe("art://localhost/42.jpg?v=1");
    expect(screens).not.toHaveBeenCalled();
    offTiles();
    offScreens();
  });

  it("followCoverProgress detaches when unstarted and repeated startCovers does not duplicate listeners", async () => {
    const unsubProgress = vi.fn();
    const onCoversProgress = vi.fn(() => unsubProgress);
    const onCoversChanged = vi.fn(() => () => undefined);
    const api = {
      ...unavailableApi,
      getCoverUrls: () => Promise.resolve({}),
      onCoversProgress,
      onCoversChanged,
    };

    const off = followCoverProgress(api, () => undefined);
    expect(onCoversProgress).toHaveBeenCalledTimes(1);
    off();
    expect(unsubProgress).toHaveBeenCalledTimes(1);

    await startCovers(api);
    await startCovers(api);
    expect(onCoversProgress).toHaveBeenCalledTimes(2);
    expect(onCoversChanged).toHaveBeenCalledTimes(1);
  });

  it("startCovers cleans up progress subscription and stays retryable if onCoversChanged throws", async () => {
    const unsubProgress = vi.fn();
    let fail = true;
    const api = {
      ...unavailableApi,
      getCoverUrls: () => Promise.resolve({}),
      onCoversProgress: vi.fn(() => unsubProgress),
      onCoversChanged: vi.fn(() => {
        if (fail) {
          fail = false;
          throw new Error("boom");
        }
        return () => undefined;
      }),
    };

    await expect(startCovers(api)).rejects.toThrow("boom");
    expect(unsubProgress).toHaveBeenCalledTimes(1);

    await startCovers(api);
    expect(api.onCoversProgress).toHaveBeenCalledTimes(2);
    expect(api.onCoversChanged).toHaveBeenCalledTimes(2);
  });
});
