import { act, renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import type { SettingsView } from "../../bindings/SettingsView";
import { ToastContext } from "../../components/toast-context";
import { PrefsProvider } from "../../shell/PrefsProvider";
import { ShellProvider } from "../../shell/ShellProvider";
import { useSettings } from "./useSettings";

describe("useSettings", () => {
  it("an older read resolving after a newer one does not win, and reload keeps one identity", async () => {
    const base = fixtureApi();
    const first = await base.getSettingsView();
    const older: SettingsView = { ...first, nav: [] };
    const newer: SettingsView = { ...first };
    const releases: Array<() => void> = [];
    let calls = 0;
    const getSettingsView = vi.fn(() => {
      const mine = ++calls;
      return new Promise<SettingsView>((resolve) => releases.push(() => resolve(mine === 1 ? older : newer)));
    });
    const api = { ...base, getSettingsView };
    const wrapper = ({ children }: { children: ReactNode }) => (
      <ApiContext.Provider value={api}>
        <ToastContext.Provider value={vi.fn()}>
          <PrefsProvider>
            <ShellProvider initialScreen="settings" captureKeys={false}>
              {children}
            </ShellProvider>
          </PrefsProvider>
        </ToastContext.Provider>
      </ApiContext.Provider>
    );
    const { result } = renderHook(() => useSettings(), { wrapper });
    await waitFor(() => expect(releases.length).toBe(1));
    const reload = result.current.reload;
    act(() => reload());
    await waitFor(() => expect(releases.length).toBe(2));
    await act(async () => releases[1]!());
    expect(result.current.view).toBe(newer);
    await act(async () => releases[0]!());
    expect(result.current.view).toBe(newer);
    expect(result.current.reload).toBe(reload);
  });
});
