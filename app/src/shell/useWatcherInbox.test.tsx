import { describe, expect, it, vi } from "vitest";
import { act, render } from "@testing-library/react";
import { ApiContext } from "../api";
import { unavailableApi } from "../api/unavailable";
import type { WatcherNotice } from "../bindings/WatcherNotice";
import { Registry } from "./store";
import { inboxSig, ShellContext, type InboxItem, type ShellApi } from "./context";
import { useWatcherInbox } from "./useWatcherInbox";

function Probe() {
  useWatcherInbox();
  return null;
}

const down: WatcherNotice = { title: "Recording isn't running", sub: "database is locked Moth keeps trying.", action: "Restart" };

async function mount(api: typeof unavailableApi) {
  const reg = new Registry<InboxItem>(inboxSig);
  const shell = { inboxItems: reg } as unknown as ShellApi;
  await act(async () => {
    render(
      <ApiContext.Provider value={api}>
        <ShellContext.Provider value={shell}>
          <Probe />
        </ShellContext.Provider>
      </ApiContext.Provider>,
    );
  });
  return reg;
}

describe("useWatcherInbox", () => {
  it("raises nothing while recording runs", async () => {
    const reg = await mount({ ...unavailableApi, getWatcherNotice: () => Promise.resolve(null) });
    expect(reg.snapshot()).toHaveLength(0);
  });

  it("offers Restart when recording is down and clears once the restart brings it back", async () => {
    const restart = vi.fn(() => Promise.resolve(null));
    const reg = await mount({ ...unavailableApi, getWatcherNotice: () => Promise.resolve(down), restartWatcher: restart });
    const item = reg.snapshot()[0]!;
    expect(item.title).toBe("Recording isn't running");
    expect(item.sub).toContain("database is locked");
    expect(item.actions[0]!.label).toBe("Restart");
    await act(async () => item.actions[0]!.run());
    expect(restart).toHaveBeenCalledOnce();
    expect(reg.snapshot()).toHaveLength(0);
  });
});
