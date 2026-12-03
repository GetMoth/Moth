import { describe, expect, it, vi } from "vitest";
import { act, render } from "@testing-library/react";
import { ApiContext } from "../api";
import { unavailableApi } from "../api/unavailable";
import { Registry } from "./store";
import { inboxSig, ShellContext, type InboxItem, type ShellApi } from "./context";
import { peekSection, takeSection } from "../screens/settings/target";
import { useHltbInbox } from "./useHltbInbox";

function Probe() {
  useHltbInbox();
  return null;
}

async function mount(notice: { title: string; sub: string } | null, go = vi.fn()) {
  const reg = new Registry<InboxItem>(inboxSig);
  const shell = { inboxItems: reg, go, revision: 0 } as unknown as ShellApi;
  const api = { ...unavailableApi, getHltbNotice: () => Promise.resolve(notice) };
  await act(async () => {
    render(
      <ApiContext.Provider value={api}>
        <ShellContext.Provider value={shell}>
          <Probe />
        </ShellContext.Provider>
      </ApiContext.Provider>,
    );
  });
  return { reg, go };
}

describe("useHltbInbox", () => {
  it("says why lengths can't be fetched and opens the IGDB key", async () => {
    const { reg, go } = await mount({ title: "Game lengths can't be fetched: HowLongToBeat refused the request", sub: "Moth tries again by itself." });
    const item = reg.snapshot()[0]!;
    expect(item.title).toContain("refused the request");
    expect(item.sub).toContain("tries again");
    await act(async () => item.actions[0]!.run());
    expect(go).toHaveBeenCalledWith("settings", { tab: "stores" });
    expect(peekSection()).toBe("igdb");
    takeSection();
  });

  it("shows nothing when lengths work", async () => {
    const { reg } = await mount(null);
    expect(reg.snapshot()).toHaveLength(0);
  });
});
