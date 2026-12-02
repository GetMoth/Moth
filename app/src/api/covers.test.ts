import { describe, expect, it } from "vitest";
import { cachedCoverUrl } from "../components/coverImage";
import { unavailableApi } from "./unavailable";
import { refreshCovers } from "./covers";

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

  it("a failing read leaves the map as it was", async () => {
    const api = { ...unavailableApi, getCoverUrls: () => Promise.reject(new Error("down")) };
    await refreshCovers(api);
    expect(cachedCoverUrl("1")).toBe("art://new");
  });
});
