import { act, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiContext } from "../api";
import type { LiveStatus } from "../bindings/LiveStatus";
import { unavailableApi } from "../api/unavailable";
import { LiveProvider } from "./LiveProvider";
import { useLiveLoad, type LiveLoad } from "./liveState";

const idle: LiveStatus = { alive: true, open_sessions: [], live: null, elsewhere: null, detection_paused_until: null };

describe("LiveProvider", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  function mount(getLiveStatus: () => Promise<LiveStatus>) {
    const seen: LiveLoad[] = [];
    function Probe() {
      seen.push(useLiveLoad());
      return null;
    }
    render(
      <ApiContext.Provider value={{ ...unavailableApi, getLiveStatus }}>
        <LiveProvider pollMs={4000}>
          <Probe />
        </LiveProvider>
      </ApiContext.Provider>,
    );
    return seen;
  }

  it("keeps one poll chain when the window becomes visible during a request, and asks once more after it", async () => {
    let finish: (s: LiveStatus) => void = () => undefined;
    const getLiveStatus = vi.fn(() => new Promise<LiveStatus>((r) => (finish = r)));
    mount(getLiveStatus);
    document.dispatchEvent(new Event("visibilitychange"));
    document.dispatchEvent(new Event("visibilitychange"));
    expect(getLiveStatus).toHaveBeenCalledTimes(1);
    await act(async () => finish(idle));
    expect(getLiveStatus).toHaveBeenCalledTimes(2);
    await act(async () => finish(idle));
    expect(getLiveStatus).toHaveBeenCalledTimes(2);
    await act(async () => void vi.advanceTimersByTime(4000));
    expect(getLiveStatus).toHaveBeenCalledTimes(3);
  });

  it("does not re-render the shell when an idle status comes back unchanged", async () => {
    const seen = mount(() => Promise.resolve({ ...idle }));
    await act(async () => void vi.advanceTimersByTime(0));
    const after = seen.length;
    await act(async () => void vi.advanceTimersByTime(12000));
    expect(seen.length).toBe(after);
  });

  it("advances fetchedAt on every poll while a session runs, though the status is equal", async () => {
    const running = { ...idle, live: { appid: "1", name: "G", start: "2026-09-26T20:14:00Z", source: "detected", paused: false, played_secs: 5 } } as unknown as LiveStatus;
    const seen = mount(() => Promise.resolve(JSON.parse(JSON.stringify(running)) as LiveStatus));
    await act(async () => void vi.advanceTimersByTime(0));
    for (let i = 0; i < 3; i++) await act(async () => void (await vi.advanceTimersByTimeAsync(4000)));
    const stamps = seen.flatMap((l) => (l.kind === "ready" ? [l.fetchedAt] : []));
    expect(new Set(stamps).size).toBeGreaterThanOrEqual(3);
  });
});
