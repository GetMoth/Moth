import { describe, expect, it, vi } from "vitest";
import { act, render, screen } from "@testing-library/react";
import { ApiContext } from "../api";
import { unavailableApi } from "../api/unavailable";
import type { LongSession } from "../bindings/LongSession";
import { ToastProvider } from "../components/Toast";
import { Registry } from "./store";
import { inboxSig, ShellContext, type InboxItem, type ShellApi } from "./context";
import { useLongSessionInbox } from "./useLongSessionInbox";

function Probe() {
  useLongSessionInbox();
  return null;
}

const long: LongSession = { id: 7, start: "2026-10-14T20:00", title: "Was all of that play?", sub: "Hades II · 9h 12m on Wed 14 Oct", keep: "Keep it", review: "Fix in Stats" };

describe("useLongSessionInbox", () => {
  it("asks about a long session, opens Tonight to fix it, and Keep clears it", async () => {
    const reg = new Registry<InboxItem>(inboxSig);
    const go = vi.fn();
    const keep = vi.fn(() => Promise.resolve());
    const shell = { inboxItems: reg, revision: 0, go } as unknown as ShellApi;
    await act(async () => {
      render(
        <ApiContext.Provider value={{ ...unavailableApi, getLongSessions: () => Promise.resolve([long]), keepLongSession: keep }}>
          <ToastProvider>
            <ShellContext.Provider value={shell}>
              <Probe />
            </ShellContext.Provider>
          </ToastProvider>
        </ApiContext.Provider>,
      );
    });
    const [item] = reg.snapshot();
    expect(item?.title).toBe("Was all of that play?");
    expect(item?.kind).toBe("Long session");
    expect(item?.sub).toBe("Hades II · 9h 12m on Wed 14 Oct");
    act(() => item?.actions.find((a) => a.id === "review")?.run());
    expect(go).toHaveBeenCalledWith("year", { tab: "time" });
    act(() => item?.actions.find((a) => a.id === "keep")?.run());
    expect(keep).toHaveBeenCalledWith(7);
    expect(reg.snapshot()).toHaveLength(0);
  });
});

describe("useLongSessionInbox when keeping fails", () => {
  it("toasts the error and brings the item back", async () => {
    const reg = new Registry<InboxItem>(inboxSig);
    const keep = vi.fn(() => Promise.reject(new Error("Could not save.")));
    const shell = { inboxItems: reg, revision: 0, go: vi.fn() } as unknown as ShellApi;
    await act(async () => {
      render(
        <ApiContext.Provider value={{ ...unavailableApi, getLongSessions: () => Promise.resolve([long]), keepLongSession: keep }}>
          <ToastProvider>
            <ShellContext.Provider value={shell}>
              <Probe />
            </ShellContext.Provider>
          </ToastProvider>
        </ApiContext.Provider>,
      );
    });
    await act(async () => reg.snapshot()[0]?.actions.find((a) => a.id === "keep")?.run());
    expect(await screen.findByText("Could not save.")).toBeInTheDocument();
    expect(reg.snapshot()).toHaveLength(1);
  });
});

describe("useLongSessionInbox when keeping fails with several sessions", () => {
  it("re-reads the list: order is kept and a session the backend dropped is not resurrected", async () => {
    const reg = new Registry<InboxItem>(inboxSig);
    const newer: LongSession = { ...long, id: 9, start: "2026-10-20T20:00", title: "Newer" };
    const gone: LongSession = { ...long, id: 5, start: "2026-10-10T20:00", title: "Gone" };
    const reads = [[newer, long, gone], [newer, long]];
    const getLongSessions = vi.fn(() => Promise.resolve(reads.shift() ?? []));
    const keep = vi.fn(() => Promise.reject(new Error("Could not save.")));
    const shell = { inboxItems: reg, revision: 0, go: vi.fn() } as unknown as ShellApi;
    await act(async () => {
      render(
        <ApiContext.Provider value={{ ...unavailableApi, getLongSessions, keepLongSession: keep }}>
          <ToastProvider>
            <ShellContext.Provider value={shell}>
              <Probe />
            </ShellContext.Provider>
          </ToastProvider>
        </ApiContext.Provider>,
      );
    });
    expect(reg.snapshot().map((i) => i.title)).toEqual(["Newer", "Was all of that play?", "Gone"]);
    await act(async () => reg.snapshot()[2]?.actions.find((a) => a.id === "keep")?.run());
    expect(await screen.findByText("Could not save.")).toBeInTheDocument();
    expect(reg.snapshot().map((i) => i.title)).toEqual(["Newer", "Was all of that play?"]);
  });

  it("toasts and leaves the list as it is when the re-read fails too", async () => {
    const reg = new Registry<InboxItem>(inboxSig);
    let n = 0;
    const getLongSessions = vi.fn(() => (n++ === 0 ? Promise.resolve([long]) : Promise.reject(new Error("offline"))));
    const keep = vi.fn(() => Promise.reject(new Error("Could not save.")));
    const shell = { inboxItems: reg, revision: 0, go: vi.fn() } as unknown as ShellApi;
    await act(async () => {
      render(
        <ApiContext.Provider value={{ ...unavailableApi, getLongSessions, keepLongSession: keep }}>
          <ToastProvider>
            <ShellContext.Provider value={shell}>
              <Probe />
            </ShellContext.Provider>
          </ToastProvider>
        </ApiContext.Provider>,
      );
    });
    await act(async () => reg.snapshot()[0]?.actions.find((a) => a.id === "keep")?.run());
    expect(await screen.findByText("Could not save.")).toBeInTheDocument();
  });
});
