import { act, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiContext } from "../api";
import type { LiveStatus } from "../bindings/LiveStatus";
import { unavailableApi } from "../api/unavailable";
import { LiveProvider } from "./LiveProvider";
import { LIVE_DRIFT_SECS, stillSame, useLiveLoad, type LiveLoad } from "./liveState";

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

  it("keeps the same state while a running session's clock advances as predicted, so the shell does not re-render every poll", async () => {
    const start = Date.now();
    const running = (secs: number) => ({ ...idle, live: { appid: "1", name: "G", start: "2026-09-26T20:14:00Z", source: "detected", paused: false, played_secs: secs } }) as unknown as LiveStatus;
    const seen = mount(() => Promise.resolve(running(5 + (Date.now() - start) / 1000)));
    await act(async () => void vi.advanceTimersByTime(0));
    const after = seen.length;
    for (let i = 0; i < 3; i++) await act(async () => void (await vi.advanceTimersByTimeAsync(4000)));
    expect(seen.length).toBe(after);
  });

  it("updates when the clock drifts from the prediction, or when the session pauses", async () => {
    let status = { ...idle, live: { appid: "1", name: "G", start: "2026-09-26T20:14:00Z", source: "detected", paused: false, played_secs: 5 } } as unknown as LiveStatus;
    const seen = mount(() => Promise.resolve(JSON.parse(JSON.stringify(status)) as LiveStatus));
    await act(async () => void vi.advanceTimersByTime(0));
    await act(async () => void (await vi.advanceTimersByTimeAsync(4000)));
    const drifted = seen.at(-1);
    expect(drifted?.kind === "ready" && drifted.status.live?.played_secs).toBe(5);
    status = { ...status, live: { ...status.live!, paused: true, played_secs: 9 } };
    await act(async () => void (await vi.advanceTimersByTimeAsync(4000)));
    const last = seen.at(-1);
    expect(last?.kind === "ready" && last.status.live?.paused).toBe(true);
  });

  it("asks again at once when the backend says the live state changed, and stops listening on unmount", async () => {
    let fire: () => void = () => undefined;
    const off = vi.fn();
    const onLiveChanged = vi.fn((cb: () => void) => ((fire = cb), off));
    const getLiveStatus = vi.fn(() => Promise.resolve({ ...idle }));
    const view = render(
      <ApiContext.Provider value={{ ...unavailableApi, getLiveStatus, onLiveChanged }}>
        <LiveProvider pollMs={4000}>{null}</LiveProvider>
      </ApiContext.Provider>,
    );
    await act(async () => void (await vi.advanceTimersByTimeAsync(0)));
    expect(getLiveStatus).toHaveBeenCalledTimes(1);
    await act(async () => void fire());
    expect(getLiveStatus).toHaveBeenCalledTimes(2);
    view.unmount();
    expect(off).toHaveBeenCalledTimes(1);
  });
});

describe("stillSame", () => {
  const at = (secs: number, paused = false) => ({ ...idle, live: { appid: "1", name: "G", start: "s", source: "detected", paused, played_secs: secs } }) as unknown as LiveStatus;
  it("treats a clock that moved by the elapsed time as unchanged", () => expect(stillSame(at(10), at(14), 4)).toBe(true));
  it("treats a clock that moved more than the drift allowance as changed", () => expect(stillSame(at(10), at(14 + LIVE_DRIFT_SECS + 1), 4)).toBe(false));
  it("treats any other field change as changed", () => expect(stillSame(at(10), { ...at(14), live: { ...at(14).live!, name: "H" } }, 4)).toBe(false));
  it("compares a paused session exactly", () => {
    expect(stillSame(at(10, true), at(10, true), 4)).toBe(true);
    expect(stillSame(at(10, true), at(14, true), 4)).toBe(false);
  });
  it("compares idle statuses exactly", () => expect(stillSame(idle, { ...idle, alive: false }, 4)).toBe(false));
});
