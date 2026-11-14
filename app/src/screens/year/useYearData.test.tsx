import { act, renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastContext } from "../../components/toast-context";
import { OverlayProvider } from "../../shell/overlays";
import { ShellProvider } from "../../shell/ShellProvider";
import { useYearData } from "./useYearData";

function setup(getYearView: ReturnType<typeof fixtureApi>["getYearView"]) {
  const api = { ...fixtureApi(), getYearView };
  const wrapper = ({ children }: { children: ReactNode }) => (
    <ApiContext.Provider value={api}>
      <ToastContext.Provider value={vi.fn()}>
        <ShellProvider initialScreen="year" captureKeys={false}>
          <OverlayProvider firstRunDue={false}>{children}</OverlayProvider>
        </ShellProvider>
      </ToastContext.Provider>
    </ApiContext.Provider>
  );
  return renderHook(() => useYearData(), { wrapper });
}

describe("useYearData errors", () => {
  it("a failed read for a new window shows the error, not the previous window's view", async () => {
    const base = fixtureApi();
    const read = vi.fn((q: Parameters<typeof base.getYearView>[0]) => (q?.window === "all" ? Promise.reject(new Error("Could not read Year.")) : base.getYearView(q)));
    const { result } = setup(read);
    await waitFor(() => expect(result.current.view).not.toBeNull());
    act(() => result.current.patch({ window: "all" }));
    await waitFor(() => expect(result.current.error).toBe("Could not read Year."));
    expect(result.current.view).toBeNull();
  });

  it("a failed refresh of the same window keeps its view and shows no error", async () => {
    const base = fixtureApi();
    let fail = false;
    const read = vi.fn((q: Parameters<typeof base.getYearView>[0]) => (fail ? Promise.reject(new Error("Could not read Year.")) : base.getYearView(q)));
    const { result } = setup(read);
    await waitFor(() => expect(result.current.view).not.toBeNull());
    fail = true;
    const before = result.current.view;
    act(() => result.current.patch({ week: 0 }));
    await act(async () => {});
    expect(result.current.view).toBe(before);
    expect(result.current.error).toBeNull();
  });

  it("a stale read resolving after a newer failure does not show the old window's view", async () => {
    const base = fixtureApi();
    let releaseFirst: () => void = () => {};
    const read = vi.fn((q: Parameters<typeof base.getYearView>[0]) => {
      if (q?.window === "all") return Promise.reject(new Error("Could not read Year."));
      return new Promise<Awaited<ReturnType<typeof base.getYearView>>>((resolve) => {
        releaseFirst = () => void base.getYearView(q).then(resolve);
      });
    });
    const { result } = setup(read);
    act(() => result.current.patch({ window: "all" }));
    await waitFor(() => expect(result.current.error).toBe("Could not read Year."));
    await act(async () => {
      releaseFirst();
      await new Promise((r) => setTimeout(r, 20));
    });
    expect(result.current.error).toBe("Could not read Year.");
    expect(result.current.view).toBeNull();
  });
});
