import { act, renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import type { TrayAction } from "../api/MothApi";
import { unavailableApi } from "../api/unavailable";
import { useShell } from "./context";
import { ShellProvider } from "./ShellProvider";

function makeApi() {
  const trays: Array<(a: TrayAction) => void> = [];
  const lives: Array<() => void> = [];
  const offTray = vi.fn();
  const offLive = vi.fn();
  const days: Array<() => void> = [];
  const api: MothApi = {
    ...unavailableApi,
    onTrayAction: (cb) => {
      trays.push(cb);
      return offTray;
    },
    onLiveChanged: (cb) => {
      lives.push(cb);
      return offLive;
    },
    onDayChanged: (cb) => {
      days.push(cb);
      return () => {};
    },
  };
  return { api, trays, lives, days, offTray, offLive };
}

function setup(api?: MothApi, initialScreen?: "tonight" | "library" | "year", captureKeys = false) {
  const wrapper = ({ children }: { children: ReactNode }) => {
    const shell = (
      <ShellProvider initialScreen={initialScreen} captureKeys={captureKeys}>
        {children}
      </ShellProvider>
    );
    return api ? <ApiContext.Provider value={api}>{shell}</ApiContext.Provider> : shell;
  };
  return renderHook(() => useShell(), { wrapper });
}

describe("ShellProvider", () => {
  it("opens and closes the game card", () => {
    const { result } = setup();
    expect(result.current.game).toBeNull();
    act(() => result.current.openGame("1145360"));
    expect(result.current.game).toBe("1145360");
    act(() => result.current.closeGame());
    expect(result.current.game).toBeNull();
  });

  it("bumps the revision when the backend says the day changed", () => {
    const { api, days } = makeApi();
    const { result } = setup(api);
    act(() => days.forEach((cb) => cb()));
    expect(result.current.revision).toBe(1);
  });

  it("opens and closes dialogs with their request", () => {
    const { result } = setup();
    act(() => result.current.openDialog({ kind: "log", appid: "10" }));
    expect(result.current.dialog).toEqual({ kind: "log", appid: "10" });
    act(() => result.current.closeDialog());
    expect(result.current.dialog).toBeNull();
  });

  it("bumps the revision by one each time", () => {
    const { result } = setup();
    expect(result.current.revision).toBe(0);
    act(() => result.current.bumpRevision());
    act(() => result.current.bumpRevision());
    expect(result.current.revision).toBe(2);
  });

  it("starts on the given screen and go() switches it and shuts the popovers", () => {
    const { result } = setup(undefined, "library");
    expect(result.current.screen).toBe("library");
    act(() => result.current.inbox.toggle());
    expect(result.current.inbox.open).toBe(true);
    act(() => result.current.go("year"));
    expect(result.current.screen).toBe("year");
    expect(result.current.inbox.open).toBe(false);
  });

  it("keeps the inbox, avatar menu and palette mutually exclusive", () => {
    const { result } = setup();
    act(() => result.current.inbox.toggle());
    act(() => result.current.profile.toggle());
    expect([result.current.inbox.open, result.current.profile.open]).toEqual([false, true]);
    act(() => result.current.palette.show());
    expect([result.current.profile.open, result.current.palette.open]).toEqual([false, true]);
    act(() => result.current.palette.toggle());
    expect(result.current.palette.open).toBe(false);
  });

  it("Escape closes only the topmost registered layer, in LAYER_ORDER, and unregistered layers stay shut", () => {
    const { result } = setup(undefined, undefined, true);
    const inbox = vi.fn();
    const game = vi.fn();
    let offInbox = () => undefined as void;
    act(() => {
      result.current.layers.register("game", game);
      offInbox = result.current.layers.register("inbox", inbox);
    });
    const escape = () => act(() => void document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
    escape();
    expect([inbox.mock.calls.length, game.mock.calls.length]).toEqual([1, 0]);
    act(() => offInbox());
    escape();
    expect([inbox.mock.calls.length, game.mock.calls.length]).toEqual([1, 1]);
  });

  it("Ctrl+K opens the palette over the inbox and the game card, closing the inbox, but not over a dialog layer", () => {
    const { result } = setup(undefined, undefined, true);
    const ctrlK = () => act(() => void document.dispatchEvent(new KeyboardEvent("keydown", { key: "k", ctrlKey: true, bubbles: true, cancelable: true })));
    act(() => {
      result.current.inbox.toggle();
      result.current.layers.register("game", vi.fn());
    });
    ctrlK();
    expect([result.current.palette.open, result.current.inbox.open]).toEqual([true, false]);
    act(() => result.current.palette.hide());
    let off = () => undefined as void;
    act(() => {
      off = result.current.layers.register("dialog", vi.fn());
    });
    ctrlK();
    expect(result.current.palette.open).toBe(false);
    act(() => off());
  });

  it("subscribes to tray and live events, opens the tray dialog, bumps on live changes, and unsubscribes", () => {
    const { api, trays, lives, offTray, offLive } = makeApi();
    const { result, unmount } = setup(api);
    expect(trays).toHaveLength(1);
    expect(lives).toHaveLength(1);
    act(() => trays[0]?.("swap"));
    expect(result.current.dialog).toEqual({ kind: "swap" });
    act(() => trays[0]?.("log"));
    expect(result.current.dialog).toEqual({ kind: "log" });
    act(() => lives[0]?.());
    expect(result.current.revision).toBe(1);
    unmount();
    expect(offTray).toHaveBeenCalledTimes(1);
    expect(offLive).toHaveBeenCalledTimes(1);
  });

  it("does not resubscribe when state changes", () => {
    const { api, trays } = makeApi();
    const { result } = setup(api);
    act(() => result.current.openGame("1"));
    act(() => result.current.bumpRevision());
    expect(trays).toHaveLength(1);
  });

  it("answers tab and named pad actions newest first, falling through on false", () => {
    const { result } = setup();
    const calls: string[] = [];
    let off = () => {};
    act(() => {
      result.current.tvTabs.register(() => void calls.push("old"));
      off = result.current.tvTabs.register(() => (calls.push("new"), false));
    });
    expect(result.current.keyCtx().tvTab(1)).toBe(true);
    expect(calls).toEqual(["new", "old"]);
    act(() => off());
    calls.length = 0;
    result.current.keyCtx().tvTab(-1);
    expect(calls).toEqual(["old"]);
    expect(result.current.keyCtx().pad("pad-y")).toBe(false);
    act(() => void result.current.padBinds.register("pad-y", () => void calls.push("y")));
    expect(result.current.keyCtx().pad("pad-y")).toBe(true);
  });

  it("steps Tonight, Library, Year with page() and tells layer listeners about a new layer", () => {
    const { result } = setup(undefined, "tonight");
    const heard = vi.fn();
    act(() => void result.current.layers.onRegister(heard));
    act(() => result.current.keyCtx().page(1));
    expect(result.current.screen).toBe("library");
    act(() => result.current.keyCtx().page(1));
    act(() => result.current.keyCtx().page(1));
    expect(result.current.screen).toBe("year");
    act(() => result.current.keyCtx().page(-1));
    expect(result.current.screen).toBe("library");
    act(() => void result.current.layers.register("log", () => {}));
    expect(heard).toHaveBeenCalledTimes(1);
    expect(result.current.keyCtx().topLayer).toBe("log");
  });
});
