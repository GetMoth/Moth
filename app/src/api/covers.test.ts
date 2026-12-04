import { describe, expect, it, vi } from "vitest";
import { cachedCoverUrl } from "../components/coverImage";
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
    const api = {
      ...unavailableApi,
      getCoverUrls: () => Promise.resolve({ "7": "art://seven" }),
      onCoversProgress: (cb: () => void) => ((progress = cb), () => undefined),
      onCoversChanged: (cb: () => void) => ((changed = cb), () => undefined),
    };
    const screens = vi.fn();
    const off = onCoverUrlsRefreshed(screens);
    const follower = vi.fn();
    followCoverProgress(api, follower);
    await startCovers(api);
    screens.mockClear();
    progress();
    await vi.waitFor(() => expect(follower).toHaveBeenCalledOnce());
    expect(cachedCoverUrl("7")).toBe("art://seven");
    expect(screens).not.toHaveBeenCalled();
    changed();
    await vi.waitFor(() => expect(screens).toHaveBeenCalledOnce());
    expect(follower).toHaveBeenCalledOnce();
    off();
  });
});
