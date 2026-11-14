import { act, renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import type { RadarItem } from "../../bindings/RadarItem";
import type { WeekTile } from "../../bindings/WeekTile";
import type { PlayResult } from "../../bindings/PlayResult";
import { ToastContext } from "../../components/toast-context";
import { useShell } from "../../shell/context";
import { ShellProvider } from "../../shell/ShellProvider";
import type { TonightData } from "./useTonightData";
import { useTonightActions } from "./useTonightActions";

const toast = vi.fn();

async function setup(overrides: Partial<MothApi> = {}) {
  const base = fixtureApi();
  const view = await base.getTonightView();
  const api: MothApi = {
    ...base,
    play: vi.fn(() => Promise.resolve({ launched: false, message: "Recording Hades." } as PlayResult)),
    liveStop: vi.fn(() => Promise.resolve(null as never)),
    livePause: vi.fn(() => Promise.resolve(null as never)),
    liveResume: vi.fn(() => Promise.resolve(null as never)),
    queueMove: vi.fn(base.queueMove.bind(base)),
    queueRemove: vi.fn(base.queueRemove.bind(base)),
    queueAdd: vi.fn(base.queueAdd.bind(base)),
    setReleaseAlert: vi.fn(base.setReleaseAlert.bind(base)),
    setGamesAtOnce: vi.fn(base.setGamesAtOnce.bind(base)),
    setGoalHours: vi.fn(base.setGoalHours.bind(base)),
    setNightReminder: vi.fn(base.setNightReminder.bind(base)),
    ...overrides,
  };
  const reload = vi.fn(() => Promise.resolve());
  const mutate = vi.fn((run: () => Promise<unknown>) => run().then(() => true, () => false));
  const data = { view, error: null, fetchedAt: 0, reload, mutate } as TonightData;
  const openLibrary = vi.fn();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <ApiContext.Provider value={api}>
      <ToastContext.Provider value={toast}>
        <ShellProvider initialScreen="tonight" captureKeys={false}>
          {children}
        </ShellProvider>
      </ToastContext.Provider>
    </ApiContext.Provider>
  );
  const hook = renderHook(() => ({ a: useTonightActions(data, openLibrary, openLibrary), shell: useShell() }), { wrapper });
  return { api, view, reload, mutate, openLibrary, ...hook };
}

beforeEach(() => toast.mockClear());

describe("useTonightActions", () => {
  it("putFirst skips the move when the add fails", async () => {
    const { result, api, mutate } = await setup({ queueAdd: vi.fn(() => Promise.reject(new Error("no"))) });
    let ok = true;
    await act(async () => {
      ok = await result.current.a.putFirst("10");
    });
    expect(ok).toBe(false);
    expect(mutate).toHaveBeenCalledTimes(1);
    expect(api.queueMove).not.toHaveBeenCalled();
  });

  it("queue actions go through mutate with the right api call", async () => {
    const { result, api, mutate } = await setup();
    const item = { appid: "10", in_up_next: false, alert: false } as RadarItem;
    await act(async () => {
      await result.current.a.move("10", 2);
      await result.current.a.remove("10");
      await result.current.a.add(item);
      await result.current.a.alert(item);
    });
    expect(api.queueMove).toHaveBeenCalledWith("10", 2);
    expect(api.queueRemove).toHaveBeenCalledWith("10");
    expect(api.queueAdd).toHaveBeenCalledWith("10");
    expect(api.setReleaseAlert).toHaveBeenCalledWith("10", true);
    expect(mutate).toHaveBeenCalledTimes(4);
  });

  it("adding a game already in Up next does nothing", async () => {
    const { result, api, mutate } = await setup();
    await act(async () => result.current.a.add({ appid: "10", in_up_next: true, alert: false } as RadarItem));
    expect(api.queueAdd).not.toHaveBeenCalled();
    expect(mutate).not.toHaveBeenCalled();
  });

  it("plan actions set lanes and goal, and toggle a night reminder", async () => {
    const { result, api } = await setup();
    const tile = { date: "2026-10-16", reminder: false, game: { appid: "10" } } as WeekTile;
    await act(async () => {
      await result.current.a.lanes(3);
      await result.current.a.goal(12);
      await result.current.a.remind(tile);
      await result.current.a.remind({ ...tile, reminder: true });
      await result.current.a.remind({ ...tile, game: null });
    });
    expect(api.setGamesAtOnce).toHaveBeenCalledWith(3);
    expect(api.setGoalHours).toHaveBeenCalledWith(12);
    expect(api.setNightReminder).toHaveBeenNthCalledWith(1, "2026-10-16", "10");
    expect(api.setNightReminder).toHaveBeenNthCalledWith(2, "2026-10-16", null);
    expect(api.setNightReminder).toHaveBeenCalledTimes(2);
  });

  it("play launches, toasts and reloads; failures toast the message and still reload", async () => {
    const ok = await setup();
    await act(async () => ok.result.current.a.play("10"));
    expect(ok.api.play).toHaveBeenCalledWith("10", undefined);
    expect(toast).toHaveBeenCalledWith(expect.stringMatching(/^Recording /));
    expect(ok.reload).toHaveBeenCalledTimes(1);

    toast.mockClear();
    const bad = await setup({ play: vi.fn(() => Promise.reject(new Error("nope"))) });
    await act(async () => bad.result.current.a.play("10"));
    expect(toast).toHaveBeenCalledWith("nope");
    expect(bad.reload).toHaveBeenCalledTimes(1);
  });

  it("asks before a hand-picked program, says Moth started it, and offers a timer when it couldn't", async () => {
    const ask = await setup({ play: vi.fn(() => Promise.resolve({ launched: false, started: false, timer: false, confirm: { file: "run-game", folder: "/g" }, problem: null } as PlayResult)) });
    await act(async () => ask.result.current.a.play("10"));
    expect(ask.result.current.shell.dialog).toMatchObject({ kind: "start", appid: "10", file: "run-game", folder: "/g" });
    expect(toast).not.toHaveBeenCalled();

    const started = await setup({ play: vi.fn(() => Promise.resolve({ launched: true, started: true, timer: false, confirm: null, problem: null, message: "Starting Hades. Moth records from now." } as PlayResult)) });
    await act(async () => started.result.current.a.play("10"));
    expect(toast).toHaveBeenCalledWith(expect.stringMatching(/^Starting .*Moth records from now\.$/));

    toast.mockClear();
    const playTimer = vi.fn(() => Promise.resolve({ timer: true } as PlayResult));
    const failed = await setup({ playTimer, play: vi.fn(() => Promise.resolve({ launched: false, started: false, timer: false, confirm: null, problem: "run-game is no longer in its folder." } as PlayResult)) });
    await act(async () => failed.result.current.a.play("10"));
    const [message, options] = toast.mock.calls[0] as [string, { action: { label: string; run: () => void } }];
    expect(message).toBe("run-game is no longer in its folder.");
    expect(options.action.label).toBe("Use a timer instead");
    await act(async () => options.action.run());
    expect(playTimer).toHaveBeenCalledWith("10");

    toast.mockClear();
    const noTimer = await setup({ playTimer: vi.fn(() => Promise.reject(new Error("No timer today."))), play: vi.fn(() => Promise.resolve({ launched: false, started: false, timer: false, confirm: null, problem: "gone" } as PlayResult)) });
    await act(async () => noTimer.result.current.a.play("10"));
    const [, again] = toast.mock.calls[0] as [string, { action: { run: () => void } }];
    await act(async () => again.action.run());
    expect(toast).toHaveBeenCalledWith("No timer today.");
  });

  it("stop and pause run the live call and reload; a failing call toasts and skips the reload", async () => {
    const ok = await setup();
    await act(async () => {
      await ok.result.current.a.stop();
      await ok.result.current.a.togglePause();
    });
    expect(ok.api.liveStop).toHaveBeenCalled();
    expect(ok.reload).toHaveBeenCalledTimes(2);

    toast.mockClear();
    const bad = await setup({ liveStop: vi.fn(() => Promise.reject(new Error("stuck"))) });
    await act(async () => bad.result.current.a.stop());
    expect(toast).toHaveBeenCalledWith("stuck");
    expect(toast.mock.calls.some(([m]) => String(m).startsWith("Saved"))).toBe(false);
    expect(bad.reload).not.toHaveBeenCalled();
  });

  it("a double click on Stop runs one liveStop", async () => {
    let finish: (v: never) => void = () => {};
    const liveStop = vi.fn(() => new Promise<never>((res) => (finish = res)));
    const s = await setup({ liveStop });
    await act(async () => {
      const first = s.result.current.a.stop();
      const second = s.result.current.a.stop();
      finish(null as never);
      await Promise.all([first, second]);
    });
    expect(liveStop).toHaveBeenCalledTimes(1);
  });

  it("the Saved toast carries Undo when stopping returned a token, and Undo calls the API then reloads", async () => {
    const undo = vi.fn(() => Promise.resolve());
    const stopped = await setup({ liveStop: vi.fn(() => Promise.resolve({ undo: "tok" } as never)), undo });
    await act(async () => stopped.result.current.a.stop());
    const [message, options] = toast.mock.calls.find(([m]) => /^Saved /.test(m as string)) as [string, { undo?: () => void }];
    expect(message).toMatch(/^Saved .* of /);
    expect(options.undo).toBeTypeOf("function");
    stopped.reload.mockClear();
    await act(async () => options.undo!());
    expect(undo).toHaveBeenCalledWith("tok");
    expect(stopped.reload).toHaveBeenCalled();
    const none = await setup({ liveStop: vi.fn(() => Promise.resolve({ undo: null } as never)) });
    toast.mockClear();
    await act(async () => none.result.current.a.stop());
    expect(toast.mock.calls.find(([m]) => /^Saved /.test(m as string))?.[1]).toBeUndefined();
  });

  it("Remove session calls liveDiscard, not liveStop, and its toast carries Undo", async () => {
    const undo = vi.fn(() => Promise.resolve());
    const liveDiscard = vi.fn(() => Promise.resolve({ undo: "tok" } as never));
    const s = await setup({ liveDiscard, undo });
    toast.mockClear();
    await act(async () => s.result.current.a.discard());
    expect(liveDiscard).toHaveBeenCalledTimes(1);
    expect(s.api.liveStop).not.toHaveBeenCalled();
    const [message, options] = toast.mock.calls.find(([m]) => /^Removed /.test(m as string)) as [string, { undo: () => void }];
    expect(message).toMatch(/^Removed the session of /);
    await act(async () => options.undo());
    expect(undo).toHaveBeenCalledWith("tok");
    expect(s.reload).toHaveBeenCalled();
  });

  it("a refused Undo says why", async () => {
    const undo = vi.fn(() => Promise.reject(new Error("Something else is recording now.")));
    const stopped = await setup({ liveStop: vi.fn(() => Promise.resolve({ undo: "tok" } as never)), undo });
    await act(async () => stopped.result.current.a.stop());
    const [, options] = toast.mock.calls.find(([m]) => /^Saved /.test(m as string)) as [string, { undo: () => void }];
    await act(async () => options.undo());
    expect(toast).toHaveBeenCalledWith("Something else is recording now.");
  });

  it("opens the swap and log dialogs, the library and a game", async () => {
    const { result, openLibrary } = await setup();
    act(() => result.current.a.swap());
    expect(result.current.shell.dialog).toEqual({ kind: "swap" });
    act(() => result.current.a.log());
    expect(result.current.shell.dialog).toEqual({ kind: "log" });
    act(() => result.current.a.openLibrary());
    expect(openLibrary).toHaveBeenCalled();
    act(() => result.current.a.openGame("10"));
    expect(result.current.shell.game).toBe("10");
  });
});
