import { act, renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastContext } from "../../components/toast-context";
import { ShellProvider } from "../../shell/ShellProvider";
import { useGameCard } from "./useGameCard";

describe("useGameCard.change", () => {
  it("ignores a second change while the first is still running", async () => {
    const wrapper = ({ children }: { children: ReactNode }) => (
      <ApiContext.Provider value={fixtureApi()}>
        <ToastContext.Provider value={vi.fn()}>
          <ShellProvider initialScreen="library" captureKeys={false}>
            {children}
          </ShellProvider>
        </ToastContext.Provider>
      </ApiContext.Provider>
    );
    const { result } = renderHook(() => useGameCard("1145360"), { wrapper });
    await waitFor(() => expect(result.current.card).not.toBeNull());
    let release: () => void = () => undefined;
    const run = vi.fn(
      () =>
        new Promise<never>((_, fail) => {
          release = () => fail(new Error("stop"));
        }),
    );
    let first: Promise<void> = Promise.resolve();
    act(() => {
      first = result.current.change(run);
      void result.current.change(run);
    });
    expect(run).toHaveBeenCalledTimes(1);
    await act(async () => {
      release();
      await first;
    });
    await act(async () => {
      await result.current.change(() => new Promise<never>((_, fail) => fail(new Error("again"))));
    });
  });
});

describe("useGameCard reads", () => {
  it("an older read resolving after a newer one does not win", async () => {
    const base = fixtureApi();
    const card = await base.getGameCard("1145360");
    const older = { ...card };
    const newer = { ...card };
    const releases: Array<() => void> = [];
    const getGameCard = vi.fn(() => {
      const mine = releases.length;
      return new Promise<Awaited<ReturnType<typeof base.getGameCard>>>((resolve) => releases.push(() => resolve(mine === 0 ? older : newer)));
    });
    const api = { ...base, getGameCard };
    const wrapper = ({ children }: { children: ReactNode }) => (
      <ApiContext.Provider value={api}>
        <ToastContext.Provider value={vi.fn()}>
          <ShellProvider initialScreen="library" captureKeys={false}>
            {children}
          </ShellProvider>
        </ToastContext.Provider>
      </ApiContext.Provider>
    );
    const { result, rerender } = renderHook(({ id }) => useGameCard(id), { wrapper, initialProps: { id: "1145360" } });
    await waitFor(() => expect(releases.length).toBe(1));
    rerender({ id: "1145360x" });
    await waitFor(() => expect(releases.length).toBe(2));
    await act(async () => releases[1]!());
    expect(result.current.card).toBe(newer);
    await act(async () => releases[0]!());
    expect(result.current.card).toBe(newer);
  });
});
