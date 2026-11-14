import { useEffect } from "react";
import { act, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DisplayPrefs } from "../bindings/DisplayPrefs";
import { DEFAULT_PREFS, usePrefs } from "./prefs";
import { PrefsProvider } from "./PrefsProvider";

type Effects = DisplayPrefs["effects"];
const held: { api?: ReturnType<typeof usePrefs> } = {};
const Probe = () => {
  const value = usePrefs();
  useEffect(() => {
    held.api = value;
  });
  return null;
};
const perf = () => document.documentElement.getAttribute("data-perf");
const pick = (effects: Effects) => act(() => held.api!.setPrefs({ ...held.api!.prefs, effects }));

beforeEach(() => {
  vi.useFakeTimers();
  localStorage.clear();
  vi.stubGlobal("requestAnimationFrame", (f: (t: number) => void) => setTimeout(() => f(performance.now()), 16) as unknown as number);
  document.documentElement.removeAttribute("data-perf");
  render(<PrefsProvider initial={{ ...DEFAULT_PREFS, effects: "full" }}><Probe /></PrefsProvider>);
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  document.documentElement.removeAttribute("data-perf");
});

describe("PrefsProvider effects", () => {
  it("sets data-perf for every fixed tier and every transition between them", () => {
    const tiers: Effects[] = ["full", "balanced", "lite"];
    for (const from of tiers) {
      for (const to of tiers) {
        pick(from);
        pick(to);
        expect(perf()).toBe(to);
      }
    }
  });

  it("auto applies the remembered tier, and leaving auto applies the fixed one", () => {
    localStorage.setItem("moth.effects.auto", JSON.stringify({ tier: "balanced", at: Date.now() }));
    pick("lite");
    pick("auto");
    expect(perf()).toBe("full");
    pick("lite");
    expect(perf()).toBe("lite");
    pick("full");
    expect(perf()).toBe("full");
  });

  it("choosing Auto again forgets an old slow verdict instead of pinning to it", () => {
    pick("auto");
    localStorage.setItem("moth.effects.auto", JSON.stringify({ tier: "lite", at: Date.now() }));
    pick("balanced");
    pick("auto");
    expect(perf()).toBe("full");
  });

  it("a governor window in flight when switching to a fixed tier cannot overwrite it", async () => {
    pick("auto");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(12_500);
    });
    pick("lite");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(30_000);
    });
    expect(perf()).toBe("lite");
  });
});
