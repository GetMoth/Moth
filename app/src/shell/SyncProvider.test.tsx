import { act, render } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../api";
import { fixtureApi } from "../api/fixture";
import { ToastProvider } from "../components/Toast";
import { ShellProvider } from "./ShellProvider";
import { SyncProvider } from "./SyncProvider";
import { useSync, type SyncState } from "./sync";

describe("SyncProvider", () => {
  it("starts one sync at a time and accepts the next after it ends", async () => {
    let finish: (v: never) => void = () => undefined;
    const api = { ...fixtureApi(), syncLibrary: vi.fn(() => new Promise<never>((r) => (finish = r))) };
    let sync: SyncState | null = null;
    function Grab() {
      sync = useSync();
      return null;
    }
    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="year">
            <SyncProvider>
              <Grab />
            </SyncProvider>
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await act(async () => {
      sync!.start("all");
      sync!.start("all");
    });
    expect(api.syncLibrary).toHaveBeenCalledTimes(1);
    await act(async () => finish({ toast: "done", notes: [], failures: [] } as never));
    await act(async () => sync!.start("all"));
    expect(api.syncLibrary).toHaveBeenCalledTimes(2);
  });

  it("releases the lock when starting a sync throws synchronously", async () => {
    let calls = 0;
    const api = {
      ...fixtureApi(),
      syncLibrary: vi.fn(() => {
        calls += 1;
        if (calls === 1) throw new Error("no bridge");
        return new Promise<never>(() => undefined);
      }),
    };
    let sync: SyncState | null = null;
    function Grab() {
      sync = useSync();
      return null;
    }
    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="year">
            <SyncProvider>
              <Grab />
            </SyncProvider>
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await act(async () => sync!.start("all"));
    expect(sync!.scope).toBeNull();
    await act(async () => sync!.start("all"));
    expect(api.syncLibrary).toHaveBeenCalledTimes(2);
  });
});
