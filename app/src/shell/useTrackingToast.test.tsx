import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../api";
import { unavailableApi } from "../api/unavailable";
import type { LiveStatus } from "../bindings/LiveStatus";
import { ToastProvider } from "../components/Toast";
import { LiveContext } from "./liveState";
import { ShellContext, type ShellApi } from "./context";
import { useTrackingToast } from "./useTrackingToast";

const status = (secs: number, source = "detected"): LiveStatus => ({ alive: true, open_sessions: [], elsewhere: null, detection_paused_until: null, live: { appid: "10", name: "Hades", start: "2026-10-22T20:00:00Z", source, paused: false, played_secs: secs } });

function Probe() {
  useTrackingToast();
  return null;
}

function mount(s: LiveStatus, openDialog = vi.fn(), liveStop = vi.fn(() => Promise.resolve({ undo: null })) as never) {
  const shell = { openDialog, padBinds: { register: () => () => {} }, keyCtx: () => ({ layerOpen: false }) } as unknown as ShellApi;
  return {
    openDialog,
    liveStop,
    ui: (
      <ApiContext.Provider value={{ ...unavailableApi, liveStop }}>
        <ShellContext.Provider value={shell}>
          <ToastProvider>
            <LiveContext.Provider value={{ kind: "ready", status: s, fetchedAt: 0 }}>
              <Probe />
            </LiveContext.Provider>
          </ToastProvider>
        </ShellContext.Provider>
      </ApiContext.Provider>
    ),
  };
}

describe("the tracking toast", () => {
  it("says what began and Not this game opens the Swap list", async () => {
    const m = mount(status(2));
    await act(async () => void render(m.ui));
    expect(screen.getByText("Recording Hades")).toBeTruthy();
    await userEvent.click(screen.getByRole("button", { name: "Not this game" }));
    expect(m.openDialog).toHaveBeenCalledWith({ kind: "swap" });
  });

  it("Undo stops the new session", async () => {
    const m = mount(status(2));
    await act(async () => void render(m.ui));
    await userEvent.click(screen.getByRole("button", { name: "Undo" }));
    expect(m.liveStop).toHaveBeenCalled();
  });

  it("stays quiet for a session that was already running or that Moth launched", async () => {
    await act(async () => void render(mount(status(900)).ui));
    expect(screen.queryByText("Recording Hades")).toBeNull();
    await act(async () => void render(mount(status(1, "launched")).ui));
    expect(screen.queryByText("Recording Hades")).toBeNull();
  });
});
