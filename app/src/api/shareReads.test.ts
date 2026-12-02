import { describe, expect, it, vi } from "vitest";
import type { MothApi } from "./MothApi";
import { shareReads } from "./shareReads";

function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function fake() {
  const reads: ReturnType<typeof deferred<unknown>>[] = [];
  const writes: ReturnType<typeof deferred<unknown>>[] = [];
  const getSettingsView = vi.fn(() => {
    const d = deferred<unknown>();
    reads.push(d);
    return d.promise;
  });
  const setSetting = vi.fn(() => {
    const d = deferred<unknown>();
    writes.push(d);
    return d.promise;
  });
  const getTonightView = vi.fn(() => Promise.resolve("tonight"));
  const api = { getSettingsView, setSetting, getTonightView } as unknown as MothApi;
  return { api: shareReads(api), getSettingsView, setSetting, getTonightView, reads, writes };
}

describe("shareReads", () => {
  it("gives callers asking while a Settings view is in flight the same answer", async () => {
    const f = fake();
    const a = f.api.getSettingsView();
    const b = f.api.getSettingsView();
    expect(f.getSettingsView).toHaveBeenCalledTimes(1);
    f.reads[0]!.resolve("view");
    await expect(a).resolves.toBe("view");
    await expect(b).resolves.toBe("view");
  });

  it("asks again once the earlier answer is in", async () => {
    const f = fake();
    const a = f.api.getSettingsView();
    f.reads[0]!.resolve("one");
    await a;
    const b = f.api.getSettingsView();
    expect(f.getSettingsView).toHaveBeenCalledTimes(2);
    f.reads[1]!.resolve("two");
    await expect(b).resolves.toBe("two");
  });

  it("shares a failure too, and the next call asks again", async () => {
    const f = fake();
    const a = f.api.getSettingsView();
    const b = f.api.getSettingsView();
    f.reads[0]!.reject(new Error("locked"));
    await expect(a).rejects.toThrow("locked");
    await expect(b).rejects.toThrow("locked");
    void f.api.getSettingsView();
    expect(f.getSettingsView).toHaveBeenCalledTimes(2);
  });

  it("never hands a read asked after a change answered one that was built before it", async () => {
    const f = fake();
    const before = f.api.getSettingsView();
    const change = f.api.setSetting("theme", "lamp");
    f.writes[0]!.resolve({});
    await change;
    const after = f.api.getSettingsView();
    expect(f.getSettingsView).toHaveBeenCalledTimes(2);
    f.reads[0]!.resolve("old");
    f.reads[1]!.resolve("new");
    await expect(before).resolves.toBe("old");
    await expect(after).resolves.toBe("new");
  });

  it("leaves other reads alone", async () => {
    const f = fake();
    await Promise.all([f.api.getTonightView(), f.api.getTonightView()]);
    expect(f.getTonightView).toHaveBeenCalledTimes(2);
  });
});
