import { act, renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import type { DataChanged } from "../../bindings/DataChanged";
import { fixtureApi } from "../../api/fixture";
import type { TonightChange } from "../../bindings/TonightChange";
import type { TonightView } from "../../bindings/TonightView";
import { ToastContext } from "../../components/toast-context";
import { OverlayProvider } from "../../shell/overlays";
import { ShellProvider } from "../../shell/ShellProvider";
import { VIEW_KEYS, cachedView, rememberView } from "../../shell/viewCache";
import { RECORDING_REFRESH_MS, useTonightData } from "./useTonightData";

describe("useTonightData.mutate", () => {
  it("is single-flight: a second change while one runs is ignored, then the next one runs", async () => {
    const api = fixtureApi();
    const wrapper = ({ children }: { children: ReactNode }) => (
      <ApiContext.Provider value={api}>
        <ToastContext.Provider value={vi.fn()}>
          <ShellProvider initialScreen="tonight" captureKeys={false}>
            <OverlayProvider firstRunDue={false}>{children}</OverlayProvider>
          </ShellProvider>
        </ToastContext.Provider>
      </ApiContext.Provider>
    );
    const { result } = renderHook(() => useTonightData(), { wrapper });
    await waitFor(() => expect(result.current.view).not.toBeNull());
    const change = await api.setGoalHours(10);
    let finish: (c: TonightChange) => void = () => undefined;
    const slow = vi.fn(() => new Promise<TonightChange>((r) => (finish = r)));
    const second = vi.fn(() => Promise.resolve(change));
    let first: Promise<boolean> = Promise.resolve(true);
    act(() => {
      first = result.current.mutate(slow);
      void result.current.mutate(second);
    });
    expect(slow).toHaveBeenCalledTimes(1);
    expect(second).not.toHaveBeenCalled();
    await act(async () => {
      finish(change);
      await first;
    });
    await act(async () => result.current.mutate(second));
    expect(second).toHaveBeenCalledTimes(1);
  });

  it("a change that completes after a reload wins over it", async () => {
    const base = fixtureApi();
    const change = await base.setGoalHours(10);
    const reloaded = { ...change.view };
    const getTonightView = vi.fn(() => base.getTonightView());
    const api = { ...base, getTonightView };
    const wrapper = ({ children }: { children: ReactNode }) => (
      <ApiContext.Provider value={api}>
        <ToastContext.Provider value={vi.fn()}>
          <ShellProvider initialScreen="tonight" captureKeys={false}>
            <OverlayProvider firstRunDue={false}>{children}</OverlayProvider>
          </ShellProvider>
        </ToastContext.Provider>
      </ApiContext.Provider>
    );
    const { result } = renderHook(() => useTonightData(), { wrapper });
    await waitFor(() => expect(result.current.view).not.toBeNull());
    let finish: (c: TonightChange) => void = () => undefined;
    let running: Promise<boolean> = Promise.resolve(true);
    act(() => {
      running = result.current.mutate(() => new Promise<TonightChange>((r) => (finish = r)));
    });
    getTonightView.mockImplementation(() => Promise.resolve(reloaded));
    await act(async () => result.current.reload());
    expect(result.current.view).toEqual(reloaded);
    await act(async () => {
      finish(change);
      await running;
    });
    expect(result.current.view).toEqual(change.view);
  });
});

describe("useTonightData.mutate cache", () => {
  it("drops the cached Library and Year views after a change", async () => {
    const api = fixtureApi();
    rememberView(api, VIEW_KEYS.library, { stale: true });
    rememberView(api, VIEW_KEYS.year({}), { stale: true });
    const wrapper = ({ children }: { children: ReactNode }) => (
      <ApiContext.Provider value={api}>
        <ToastContext.Provider value={vi.fn()}>
          <ShellProvider initialScreen="tonight" captureKeys={false}>
            <OverlayProvider firstRunDue={false}>{children}</OverlayProvider>
          </ShellProvider>
        </ToastContext.Provider>
      </ApiContext.Provider>
    );
    const { result } = renderHook(() => useTonightData(), { wrapper });
    await waitFor(() => expect(result.current.view).not.toBeNull());
    const change = await api.setGoalHours(10);
    await act(async () => {
      await result.current.mutate(() => Promise.resolve(change));
    });
    expect(cachedView(api, VIEW_KEYS.library)).toBeNull();
    expect(cachedView(api, VIEW_KEYS.year({}))).toBeNull();
    expect(cachedView(api, VIEW_KEYS.tonight)).not.toBeNull();
  });
});

describe("useTonightData refresh schedule", () => {
  it("does not poll while idle, reloads on data_changed and visibilitychange, and polls only while recording", async () => {
    vi.useFakeTimers();
    try {
      const base = fixtureApi();
      const baseView = await base.getTonightView();
      let currentView: TonightView = { ...baseView, now: { ...baseView.now, state: "idle" } };
      let dataChanged: (change: DataChanged) => void = () => undefined;
      const getTonightView = vi.fn(() => Promise.resolve(currentView));
      const api = {
        ...base,
        getTonightView,
        onDataChanged: (cb: (change: DataChanged) => void) => {
          dataChanged = cb;
          return () => undefined;
        },
      };
      const wrapper = ({ children }: { children: ReactNode }) => (
        <ApiContext.Provider value={api}>
          <ToastContext.Provider value={vi.fn()}>
            <ShellProvider initialScreen="tonight" captureKeys={false}>
              <OverlayProvider firstRunDue={false}>{children}</OverlayProvider>
            </ShellProvider>
          </ToastContext.Provider>
        </ApiContext.Provider>
      );
      renderHook(() => useTonightData(), { wrapper });
      await act(async () => {
        await Promise.resolve();
      });
      expect(getTonightView).toHaveBeenCalledTimes(1);

      // Idle: 5 minutes elapse with zero polls.
      await act(async () => {
        await vi.advanceTimersByTimeAsync(5 * 60_000);
      });
      expect(getTonightView).toHaveBeenCalledTimes(1);

      // Returning to the window triggers a refresh.
      await act(async () => {
        document.dispatchEvent(new Event("visibilitychange"));
        await Promise.resolve();
      });
      expect(getTonightView).toHaveBeenCalledTimes(2);

      // Switching to recording via data_changed enables the active-session interval.
      currentView = { ...baseView, now: { ...baseView.now, state: "recording" } };
      await act(async () => {
        dataChanged({ areas: ["sessions"] });
        await Promise.resolve();
      });
      expect(getTonightView).toHaveBeenCalledTimes(3);

      await act(async () => {
        await vi.advanceTimersByTimeAsync(RECORDING_REFRESH_MS);
      });
      expect(getTonightView).toHaveBeenCalledTimes(4);
    } finally {
      vi.useRealTimers();
    }
  });
});
