import { act, render, screen } from "@testing-library/react";
import { ToastProvider } from "../components/Toast";
import { peekSection } from "../screens/settings/target";
import { takeInstallRequest } from "./updateRetry";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../api";
import { unavailableApi } from "../api/unavailable";
import type { UpdateView } from "../bindings/UpdateView";
import { inboxSig, ShellContext, type InboxItem, type ShellApi } from "./context";
import { OverlayContext, type Overlays } from "./overlayContext";
import { Registry } from "./store";
import { useUpdateInbox } from "./useUpdateInbox";

const view: UpdateView = {
  status: "available",
  current: "0.3.2",
  latest: "0.4.0",
  title: "Moth 0.4 is available",
  sub: "",
  check_label: "Look for updates",
  install_label: "Update",
  notes: null,
  notes_heading: "What's new",
  auto_check: true,
  count_me: true,
  count_note_seen: true,
  auto_check_label: "",
  auto_check_sub: "",
  checked_line: "Looked for updates today, 09:12",
  inbox: { retry: false, title: "Moth 0.4 is ready", sub: "Faster sync.", download: "Download", later: "Later" },
  sync_strip: { text: "Update Moth to keep syncing with Steam Deck", sub: "Nothing is lost.", action: "Update Moth", update_here: true },
};

function Probe({ onStrip }: { onStrip: (s: UpdateView["sync_strip"]) => void }) {
  onStrip(useUpdateInbox());
  return null;
}

async function mount(api: typeof unavailableApi, go = vi.fn(), openCount = vi.fn()) {
  const reg = new Registry<InboxItem>(inboxSig);
  const shell = { inboxItems: reg, go, revision: 0 } as unknown as ShellApi;
  const overlays = { openCount } as unknown as Overlays;
  const strips: UpdateView["sync_strip"][] = [];
  await act(async () => {
    render(
      <ApiContext.Provider value={api}>
        <ShellContext.Provider value={shell}>
          <OverlayContext.Provider value={overlays}>
            <ToastProvider>
              <Probe onStrip={(s) => strips.push(s)} />
            </ToastProvider>
          </OverlayContext.Provider>
        </ShellContext.Provider>
      </ApiContext.Provider>,
    );
  });
  return { reg, strips, go, openCount };
}

describe("useUpdateInbox", () => {
  it("raises nothing when no update is waiting", async () => {
    const { reg, strips } = await mount({ ...unavailableApi, getUpdateView: () => Promise.resolve({ ...view, inbox: null, sync_strip: null }) });
    expect(reg.snapshot()).toHaveLength(0);
    expect(strips.at(-1)).toBeNull();
  });

  it("offers Download (to About) and Later, which asks the backend to hold it back", async () => {
    const defer = vi.fn(() => Promise.resolve());
    const { reg, go } = await mount({ ...unavailableApi, getUpdateView: () => Promise.resolve(view), deferUpdate: defer });
    const item = reg.snapshot()[0]!;
    expect(item.title).toBe("Moth 0.4 is ready");
    expect(item.actions.map((a) => a.label)).toEqual(["Download", "Later"]);
    await act(async () => item.actions[0]!.run());
    expect(go).toHaveBeenCalledWith("settings", { tab: "about" });
    await act(async () => item.actions[1]!.run());
    expect(defer).toHaveBeenCalledOnce();
    expect(reg.snapshot()).toHaveLength(0);
  });

  it("after a failed install offers Update, which opens Help & about and asks it to install again", async () => {
    const failed = { ...view, inbox: { retry: true, title: "Moth 0.4.0 didn't install. Press Update to try again.", sub: "Faster sync.", download: "Update", later: "Later" } };
    const { reg, go } = await mount({ ...unavailableApi, getUpdateView: () => Promise.resolve(failed) });
    const item = reg.snapshot()[0]!;
    expect(item.title).toBe("Moth 0.4.0 didn't install. Press Update to try again.");
    expect(item.actions.map((a) => a.label)).toEqual(["Update", "Later"]);
    takeInstallRequest();
    await act(async () => item.actions[0]!.run());
    expect(go).toHaveBeenCalledWith("settings", { tab: "about" });
    expect(peekSection()).toBe("about");
    expect(takeInstallRequest()).toBe(true);
  });

  it("toasts an installer that stopped while Moth was open, with Update, and looks at the row again", async () => {
    let fail: (message: string) => void = () => undefined;
    let looks = 0;
    const api = {
      ...unavailableApi,
      getUpdateView: () => (looks++, Promise.resolve(view)),
      onUpdateFailed: (cb: (message: string) => void) => ((fail = cb), () => undefined),
    };
    await mount(api);
    const before = looks;
    await act(async () => fail("The update didn't install (error 2). Press Update to try again."));
    expect(screen.getByText("The update didn't install (error 2). Press Update to try again.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Update" })).toBeInTheDocument();
    expect(looks).toBe(before + 1);
  });

  it("hands back the sync strip, which has no dismiss", async () => {
    const { strips } = await mount({ ...unavailableApi, getUpdateView: () => Promise.resolve(view) });
    expect(strips.at(-1)).toEqual(view.sync_strip);
  });

  it("skips its 10-minute look while the page is hidden and looks once when it is shown again", async () => {
    let hidden = false;
    const spy = vi.spyOn(document, "hidden", "get").mockImplementation(() => hidden);
    const show = (h: boolean) => act(() => {
      hidden = h;
      document.dispatchEvent(new Event("visibilitychange"));
    });
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
    try {
      const look = vi.fn(() => Promise.resolve(view));
      await mount({ ...unavailableApi, getUpdateView: look });
      expect(look).toHaveBeenCalledTimes(1);
      show(true);
      show(false);
      expect(look).toHaveBeenCalledTimes(1);
      show(true);
      act(() => void vi.advanceTimersByTime(25 * 60_000));
      expect(look).toHaveBeenCalledTimes(1);
      show(false);
      expect(look).toHaveBeenCalledTimes(2);
      show(true);
      show(false);
      expect(look).toHaveBeenCalledTimes(2);
      act(() => void vi.advanceTimersByTime(10 * 60_000));
      expect(look).toHaveBeenCalledTimes(3);
    } finally {
      vi.useRealTimers();
      spy.mockRestore();
    }
  });

  it("raises a Moth's user count item while unanswered and opens the count dialog", async () => {
    const openCount = vi.fn();
    const { reg } = await mount(
      { ...unavailableApi, getUpdateView: () => Promise.resolve({ ...view, inbox: null, count_note_seen: false, count_me: true }) },
      vi.fn(),
      openCount,
    );
    const item = reg.snapshot().find((i) => i.title === "Moth's user count");
    expect(item).toBeDefined();
    expect(item!.actions).toHaveLength(1);
    await act(async () => item!.actions[0]!.run());
    expect(openCount).toHaveBeenCalledOnce();
  });

  it("omits the user count item once answered or opted out", async () => {
    const first = await mount({ ...unavailableApi, getUpdateView: () => Promise.resolve({ ...view, inbox: null, count_note_seen: true, count_me: true }) });
    expect(first.reg.snapshot().find((i) => i.title === "Moth's user count")).toBeUndefined();
    const second = await mount({ ...unavailableApi, getUpdateView: () => Promise.resolve({ ...view, inbox: null, count_note_seen: false, count_me: false }) });
    expect(second.reg.snapshot().find((i) => i.title === "Moth's user count")).toBeUndefined();
  });
});
