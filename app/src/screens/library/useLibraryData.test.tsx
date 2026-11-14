import { act, renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastContext } from "../../components/toast-context";
import { ShellProvider } from "../../shell/ShellProvider";
import { useLibraryData } from "./useLibraryData";

describe("useLibraryData.mutate", () => {
  it("runs one mutation at a time, so a double click cannot repeat it", async () => {
    const wrapper = ({ children }: { children: ReactNode }) => (
      <ApiContext.Provider value={fixtureApi()}>
        <ToastContext.Provider value={vi.fn()}>
          <ShellProvider initialScreen="library" captureKeys={false}>
            {children}
          </ShellProvider>
        </ToastContext.Provider>
      </ApiContext.Provider>
    );
    const { result } = renderHook(() => useLibraryData(), { wrapper });
    await waitFor(() => expect(result.current.view).not.toBeNull());
    let release: () => void = () => undefined;
    const run = vi.fn(
      () =>
        new Promise<never>((_, fail) => {
          release = () => fail(new Error("stop"));
        }),
    );
    let first: Promise<boolean> = Promise.resolve(false);
    let second = true;
    await act(async () => {
      first = result.current.mutate(run);
      second = await result.current.mutate(run);
    });
    expect(second).toBe(false);
    expect(run).toHaveBeenCalledTimes(1);
    await act(async () => {
      release();
      await first;
    });
    const again = vi.fn(() => Promise.reject(new Error("x")));
    await act(async () => void (await result.current.mutate(again)));
    expect(again).toHaveBeenCalledTimes(1);
  });
});
