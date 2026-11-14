import { act, renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import type { LaunchFailure } from "../bindings/LaunchFailure";
import type { PlayResult } from "../bindings/PlayResult";
import { ToastContext } from "../components/toast-context";
import { useShell } from "./context";
import { ShellProvider } from "./ShellProvider";
import { DisplayContext } from "./display";
import { useLaunchFailures, usePlayGame } from "./usePlayGame";

const result = (r: Partial<PlayResult>) => ({ launched: false, started: false, timer: false, confirm: null, problem: null, umu: null, message: "", ...r }) as PlayResult;

describe("Play messages and failed starts", () => {
  it("a game that closed right away opens the card that says why and what to try", () => {
    let fire: (f: LaunchFailure) => void = () => undefined;
    const api: MothApi = { ...fixtureApi(), onLaunchFailed: (cb) => ((fire = cb), () => undefined) };
    const wrapper = ({ children }: { children: ReactNode }) => (
      <ApiContext.Provider value={api}>
        <ToastContext.Provider value={vi.fn()}>
          <ShellProvider initialScreen="tonight" captureKeys={false}>
            {children}
          </ShellProvider>
        </ToastContext.Provider>
      </ApiContext.Provider>
    );
    const { result: shell } = renderHook(
      () => {
        useLaunchFailures();
        return useShell();
      },
      { wrapper },
    );
    const failure: LaunchFailure = { appid: "gog:1", name: "Hades", reason: "The game closed right after starting.", cause: "closed_right_away", fixes: [] };
    act(() => fire(failure));
    expect(shell.current.dialog).toEqual({ kind: "wontstart", failure });
  });
});

describe("Play on TV", () => {
  const setup = (tv: boolean) => {
    const play = vi.fn(() => Promise.resolve(result({ timer: true })));
    const api: MothApi = { ...fixtureApi(), play };
    const wrapper = ({ children }: { children: ReactNode }) => (
      <ApiContext.Provider value={api}>
        <ToastContext.Provider value={vi.fn()}>
          <DisplayContext.Provider value={{ mode: "auto", setMode: () => {}, tv, deck: false }}>
            <ShellProvider initialScreen="tonight" captureKeys={false}>
              {children}
            </ShellProvider>
          </DisplayContext.Provider>
        </ToastContext.Provider>
      </ApiContext.Provider>
    );
    return { play, ...renderHook(() => usePlayGame(), { wrapper }) };
  };

  it("launches on TV too: no launch flag is sent", async () => {
    const { play, result: hook } = setup(true);
    await act(async () => void (await hook.current("10", "Hades")));
    expect(play).toHaveBeenCalledWith("10", undefined);
  });

  it("launches as before on the desktop", async () => {
    const { play, result: hook } = setup(false);
    await act(async () => void (await hook.current("10", "Hades", true)));
    expect(play).toHaveBeenCalledWith("10", true);
  });
});
