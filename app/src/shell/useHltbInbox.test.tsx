import { describe, expect, it, vi } from "vitest";
import { act, render } from "@testing-library/react";
import { ApiContext } from "../api";
import { unavailableApi } from "../api/unavailable";
import { Registry } from "./store";
import { inboxSig, ShellContext, type InboxItem, type ShellApi } from "./context";
import { OverlayContext, type Overlays } from "./overlayContext";
import { useHltbInbox } from "./useHltbInbox";

function Probe() {
  useHltbInbox();
  return null;
}

async function mount(notice: { title: string; sub: string } | null) {
  const reg = new Registry<InboxItem>(inboxSig);
  const shell = { inboxItems: reg, go: vi.fn(), revision: 0 } as unknown as ShellApi;
  const api = { ...unavailableApi, getHltbNotice: () => Promise.resolve(notice) };
  const overlays = { openIgdbKey: vi.fn(), openTypeLengths: vi.fn() } as unknown as Overlays;
  await act(async () => {
    render(
      <ApiContext.Provider value={api}>
        <ShellContext.Provider value={shell}>
          <OverlayContext.Provider value={overlays}>
            <Probe />
          </OverlayContext.Provider>
        </ShellContext.Provider>
      </ApiContext.Provider>,
    );
  });
  return { reg, overlays };
}

describe("useHltbInbox", () => {
  it("says why lengths can't be fetched and offers Type lengths and the IGDB key", async () => {
    const { reg, overlays } = await mount({ title: "Game lengths can't be fetched", sub: "HowLongToBeat refused the request. Moth tries again by itself; 3 games have no length until then." });
    const item = reg.snapshot()[0]!;
    expect(item.title).toBe("Game lengths can't be fetched");
    expect(item.sub).toContain("3 games have no length until then");
    expect(item.actions.map((a) => [a.label, a.icon])).toEqual([
      ["Type lengths", "pencil-simple"],
      ["Add an IGDB key", "key"],
    ]);
    await act(async () => item.actions[0]!.run());
    expect(overlays.openTypeLengths).toHaveBeenCalledTimes(1);
    await act(async () => item.actions[1]!.run());
    expect(overlays.openIgdbKey).toHaveBeenCalledTimes(1);
  });

  it("shows nothing when lengths work", async () => {
    const { reg } = await mount(null);
    expect(reg.snapshot()).toHaveLength(0);
  });
});
