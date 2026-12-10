import { act, renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastContext } from "../../components/toast-context";
import { OverlayProvider } from "../../shell/overlays";
import { ShellProvider } from "../../shell/ShellProvider";
import { useYearData } from "./useYearData";

function setup(getYearView: ReturnType<typeof fixtureApi>["getYearView"], extra: Partial<ReturnType<typeof fixtureApi>> = {}) {
  const api = { ...fixtureApi(), getYearView, ...extra };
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

describe("useYearData edit", () => {
  it("an older read still in flight does not overwrite the view an edit returned", async () => {
    const base = fixtureApi();
    const first = await base.getYearView();
    const edited = { ...first, empty: { ...first.empty } };
    const slow: Array<() => void> = [];
    let calls = 0;
    const read = vi.fn((q: Parameters<typeof base.getYearView>[0]) => {
      calls += 1;
      if (calls === 1) return base.getYearView(q);
      return new Promise<Awaited<ReturnType<typeof base.getYearView>>>((resolve) => {
        slow.push(() => resolve({ ...first, empty: { ...first.empty } }));
      });
    });
    const editYearSession = vi.fn(() => base.editYearSession({ action: "delete", id: 0 }).then((c) => ({ ...c, view: edited })));
    const { result } = setup(read, { editYearSession });
    await waitFor(() => expect(result.current.view).not.toBeNull());
    act(() => result.current.patch({ week: 0, month: 0 }));
    await waitFor(() => expect(slow.length).toBe(1));
    await act(async () => {
      await result.current.edit({ action: "delete", id: 0 });
    });
    expect(result.current.view).toBe(edited);
    await act(async () => {
      slow.forEach((release) => release());
      await new Promise((r) => setTimeout(r, 20));
    });
    expect(result.current.view).toBe(edited);
  });
});
