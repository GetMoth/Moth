import { describe, expect, it, vi } from "vitest";
import { VIEW_KEYS, cachedView, forgetViews, prefetchView, rememberView } from "./viewCache";

describe("viewCache", () => {
  it("gives a screen back the last view it showed, per backend", () => {
    const a = {};
    const b = {};
    rememberView(a, VIEW_KEYS.tonight, { n: 1 }, 100);
    expect(cachedView(a, VIEW_KEYS.tonight)).toEqual({ view: { n: 1 }, at: 100 });
    expect(cachedView(b, VIEW_KEYS.tonight)).toBeNull();
    expect(cachedView(a, VIEW_KEYS.library)).toBeNull();
  });

  it("keys the Year view by its query and the card by its game", () => {
    expect(VIEW_KEYS.year({ window: "year", month: 0 })).not.toBe(VIEW_KEYS.year({ window: "year", month: 3 }));
    expect(VIEW_KEYS.card("10")).not.toBe(VIEW_KEYS.card("11"));
  });

  it("forgets everything for a backend", () => {
    const a = {};
    rememberView(a, "k", 1);
    forgetViews(a);
    expect(cachedView(a, "k")).toBeNull();
  });

  it("does not cache a prefetch that was started before the views were forgotten", async () => {
    const api = {};
    let resolve: (v: string) => void = () => {};
    prefetchView(api, "card:2", () => new Promise<string>((r) => (resolve = r)), 1000, 0);
    forgetViews(api);
    resolve("old");
    await Promise.resolve();
    await Promise.resolve();
    expect(cachedView(api, "card:2")).toBeNull();
  });

  it("an old request settling after forgetViews does not free a newer request's slot", async () => {
    const api = {};
    let finishOld: (v: string) => void = () => {};
    prefetchView(api, "card:9", () => new Promise<string>((r) => (finishOld = r)), 1000, 0);
    forgetViews(api);
    const newer = vi.fn(() => new Promise<string>(() => undefined));
    prefetchView(api, "card:9", newer, 1000, 0);
    finishOld("old");
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
    prefetchView(api, "card:9", newer, 1000, 0);
    expect(newer).toHaveBeenCalledOnce();
  });

  it("prefetches once while a request is in flight and not at all while the cached view is fresh", async () => {
    const api = {};
    const load = vi.fn(() => Promise.resolve("card"));
    prefetchView(api, "card:1", load, 1000, 0);
    prefetchView(api, "card:1", load, 1000, 0);
    expect(load).toHaveBeenCalledTimes(1);
    await Promise.resolve();
    await Promise.resolve();
    expect(cachedView(api, "card:1")?.view).toBe("card");
    prefetchView(api, "card:1", load, 60_000, Date.now());
    expect(load).toHaveBeenCalledTimes(1);
  });

  it("refetches a stale entry and swallows a failed prefetch", async () => {
    const api = {};
    rememberView(api, "card:2", "old", 0);
    const load = vi.fn(() => Promise.reject(new Error("no")));
    prefetchView(api, "card:2", load, 1000, 5000);
    expect(load).toHaveBeenCalledTimes(1);
    await Promise.resolve();
    await Promise.resolve();
    expect(cachedView(api, "card:2")?.view).toBe("old");
  });

  it("does not let a prefetch started before a newer remember overwrite it", async () => {
    const api = {};
    let finish: (v: string) => void = () => undefined;
    prefetchView(api, "card:3", () => new Promise<string>((r) => (finish = r)), 1000, 0);
    rememberView(api, "card:3", "newer");
    finish("stale");
    await Promise.resolve();
    await Promise.resolve();
    expect(cachedView(api, "card:3")?.view).toBe("newer");
  });
});

describe("sameView", () => {
  it("is true for equal content and false for a change", async () => {
    const { sameView } = await import("./viewCache");
    expect(sameView({ a: [1, 2] }, { a: [1, 2] })).toBe(true);
    expect(sameView({ a: [1, 2] }, { a: [1, 3] })).toBe(false);
    expect(sameView(null, { a: 1 })).toBe(false);
  });
});
