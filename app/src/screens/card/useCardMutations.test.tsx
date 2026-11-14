import { act, renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import type { GameCardView } from "../../bindings/GameCardView";
import type { PlayKind } from "../../bindings/PlayKind";
import type { PlayResult } from "../../bindings/PlayResult";
import { ToastContext } from "../../components/toast-context";
import { useShell } from "../../shell/context";
import { ShellProvider } from "../../shell/ShellProvider";
import { useCardMutations } from "./useCardMutations";

const toast = vi.fn();
const change = vi.fn((run: () => Promise<unknown>) => run().then(() => undefined));

async function setup(appid: string, overrides: Partial<MothApi> = {}, edit: (card: GameCardView) => GameCardView = (c) => c) {
  const base = fixtureApi();
  const card = edit(await base.getGameCard(appid));
  const api: MothApi = {
    ...base,
    play: vi.fn(() => Promise.resolve({ launched: true, message: "Launching Hades. Moth records once it opens." } as PlayResult)),
    livePause: vi.fn(() => Promise.resolve(null as never)),
    liveResume: vi.fn(() => Promise.resolve(null as never)),
    setGameStatus: vi.fn(base.setGameStatus.bind(base)),
    setUpNext: vi.fn(base.setUpNext.bind(base)),
    setGameAlert: vi.fn(base.setGameAlert.bind(base)),
    setGamePin: vi.fn(base.setGamePin.bind(base)),
    setGameDue: vi.fn(base.setGameDue.bind(base)),
    moveToFront: vi.fn(base.moveToFront.bind(base)),
    fixHours: vi.fn(base.fixHours.bind(base)),
    setCopyOwnership: vi.fn(base.setCopyOwnership.bind(base)),
    hideGame: vi.fn(base.hideGame.bind(base)),
    showGameAgain: vi.fn(base.showGameAgain.bind(base)),
    splitCopy: vi.fn(base.splitCopy.bind(base)),
    resolveStoreHours: vi.fn(base.resolveStoreHours.bind(base)),
    ...overrides,
  };
  const wrapper = ({ children }: { children: ReactNode }) => (
    <ApiContext.Provider value={api}>
      <ToastContext.Provider value={toast}>
        <ShellProvider initialScreen="library" captureKeys={false}>
          {children}
        </ShellProvider>
      </ToastContext.Provider>
    </ApiContext.Provider>
  );
  const hook = renderHook(() => ({ m: useCardMutations(card, change), shell: useShell() }), { wrapper });
  return { api, card, ...hook };
}

const withPlay = (kind: PlayKind | null) => (card: GameCardView): GameCardView => ({
  ...card,
  actions: { ...card.actions, play: kind ? { kind, label: kind, icon: "play" } : null },
});

beforeEach(() => {
  toast.mockClear();
  change.mockClear();
});

describe("useCardMutations", () => {
  it("routes every plain change through `change` to the right api call", async () => {
    const { result, api } = await setup("1145360");
    const appid = "1145360";
    await act(async () => {
      result.current.m.setStatus("finished");
      result.current.m.setPin(2);
      result.current.m.setDue("2026-11-01");
      result.current.m.moveToFront();
      result.current.m.fixHours({ kind: "x" } as never);
      result.current.m.setCopyOwnership("1145360", "physical");
      result.current.m.hide("not_a_game");
      result.current.m.showAgain();
      result.current.m.splitCopy("gog:1");
    });
    expect(api.setGameStatus).toHaveBeenCalledWith(appid, "finished");
    expect(api.setGamePin).toHaveBeenCalledWith(appid, 2);
    expect(api.setGameDue).toHaveBeenCalledWith(appid, "2026-11-01");
    expect(api.moveToFront).toHaveBeenCalledWith(appid);
    expect(api.fixHours).toHaveBeenCalledWith(appid, { kind: "x" });
    expect(api.setCopyOwnership).toHaveBeenCalledWith(appid, "1145360", "physical");
    expect(api.hideGame).toHaveBeenCalledWith(appid, "not_a_game");
    expect(api.showGameAgain).toHaveBeenCalledWith(appid);
    expect(api.splitCopy).toHaveBeenCalledWith(appid, "gog:1");
    expect(change).toHaveBeenCalledTimes(9);
  });

  it("toggles up next and the release bell against the card's current state", async () => {
    const { result, api, card } = await setup("1145350");
    const upNext = card.actions.up_next?.on ?? false;
    const bell = card.actions.extra.kind === "bell" && card.actions.extra.on;
    await act(async () => {
      result.current.m.toggleUpNext();
      result.current.m.toggleBell();
    });
    expect(api.setUpNext).toHaveBeenCalledWith("1145350", !upNext);
    expect(api.setGameAlert).toHaveBeenCalledWith("1145350", !bell);
  });

  it("log time closes the card and opens the log dialog for this game", async () => {
    const { result } = await setup("1145360");
    act(() => result.current.shell.openGame("1145360"));
    act(() => result.current.m.logTime());
    expect(result.current.shell.game).toBeNull();
    expect(result.current.shell.dialog).toEqual({ kind: "log", appid: "1145360" });
  });

  it("play pauses, resumes or starts depending on the card's play action", async () => {
    const pause = await setup("1030300", {}, withPlay("pause"));
    await act(async () => pause.result.current.m.play());
    expect(pause.api.livePause).toHaveBeenCalled();
    expect(pause.result.current.shell.revision).toBe(1);

    const resume = await setup("1030300", {}, withPlay("resume"));
    await act(async () => resume.result.current.m.play());
    expect(resume.api.liveResume).toHaveBeenCalled();

    const start = await setup("1145360", {}, withPlay("start"));
    await act(async () => start.result.current.m.play());
    expect(start.api.play).toHaveBeenCalledWith("1145360", undefined);
    await waitFor(() => expect(toast).toHaveBeenCalledWith(expect.stringMatching(/^Launching /)));
  });

  it("says it is recording when the game did not need launching, and does nothing without a play action", async () => {
    const rec = await setup("1145360", { play: vi.fn(() => Promise.resolve({ launched: false, message: "Recording Hades." } as PlayResult)) }, withPlay("start"));
    await act(async () => rec.result.current.m.play());
    expect(toast).toHaveBeenCalledWith(expect.stringMatching(/^Recording /));

    toast.mockClear();
    const none = await setup("1145360", {}, withPlay(null));
    await act(async () => none.result.current.m.play());
    expect(none.api.play).not.toHaveBeenCalled();
    expect(toast).not.toHaveBeenCalled();
  });

  it("toasts the error and does not bump the revision when play fails", async () => {
    const { result } = await setup("1145360", { play: vi.fn(() => Promise.reject(new Error("boom"))) }, withPlay("start"));
    await act(async () => result.current.m.play());
    expect(toast).toHaveBeenCalledWith("boom");
    expect(result.current.shell.revision).toBe(0);
  });

  it("store-hours fixes call resolveStoreHours only when the card has that alert", async () => {
    const { result, api, card } = await setup("1145360");
    const alert = card.alerts.find((a) => a.kind === "store_hours");
    await act(async () => {
      if (alert?.kind === "store_hours") {
        result.current.m.ignoreStore(alert);
        result.current.m.fixStore(alert);
      }
    });
    if (alert?.kind === "store_hours") {
      expect(api.resolveStoreHours).toHaveBeenCalledWith("1145360", alert.appid, alert.store, Number(alert.store_minutes), "ignore");
      expect(api.resolveStoreHours).toHaveBeenCalledWith("1145360", alert.appid, alert.store, Number(alert.store_minutes), "fix");
    } else {
      expect(api.resolveStoreHours).not.toHaveBeenCalled();
    }
  });
});
