import { describe, expect, it, vi } from "vitest";
import type { MothApi } from "../api/MothApi";
import type { SettingsView } from "../bindings/SettingsView";
import { sameJson, sharedSettingsView } from "./sharedSettingsView";

describe("sharedSettingsView", () => {
  it("shares one request between callers of the same revision while it is in flight", async () => {
    let finish: (v: SettingsView) => void = () => undefined;
    const getSettingsView = vi.fn(() => new Promise<SettingsView>((r) => (finish = r)));
    const api = { getSettingsView } as unknown as MothApi;
    const a = sharedSettingsView(api, 1);
    const b = sharedSettingsView(api, 1);
    expect(a).toBe(b);
    expect(getSettingsView).toHaveBeenCalledTimes(1);
    finish({} as SettingsView);
    await a;
    void sharedSettingsView(api, 1);
    expect(getSettingsView).toHaveBeenCalledTimes(2);
  });

  it("asks again for a new revision and forgets a failed request", async () => {
    const getSettingsView = vi.fn(() => Promise.reject(new Error("x")));
    const api = { getSettingsView } as unknown as MothApi;
    await expect(sharedSettingsView(api, 1)).rejects.toThrow("x");
    await expect(sharedSettingsView(api, 1)).rejects.toThrow("x");
    await expect(sharedSettingsView(api, 2)).rejects.toThrow("x");
    expect(getSettingsView).toHaveBeenCalledTimes(3);
  });
});

describe("sameJson", () => {
  it("keeps the previous value when the next one is equal", () => {
    const prev = [{ a: 1 }];
    expect(sameJson(prev, [{ a: 1 }])).toBe(prev);
  });
  it("takes the next value when it differs", () => {
    const next = [{ a: 2 }];
    expect(sameJson([{ a: 1 }], next)).toBe(next);
  });
});
