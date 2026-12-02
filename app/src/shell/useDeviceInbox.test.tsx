import { act, render } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import type { DecisionsView } from "../bindings/DecisionsView";
import { wantSection, peekSection, takeSection } from "../screens/settings/target";
import { inboxSig, ShellContext, type InboxItem, type ShellApi } from "./context";
import { Registry } from "./store";
import { useDeviceInbox } from "./useDeviceInbox";

function Probe() {
  return useDeviceInbox();
}

async function mount(over: Partial<MothApi>) {
  const reg = new Registry<InboxItem>(inboxSig);
  const openGame = vi.fn();
  const go = vi.fn();
  const shell = { inboxItems: reg, revision: 0, openGame, go, layers: { register: () => () => undefined } } as unknown as ShellApi;
  const base = fixtureApi();
  await act(async () => {
    render(
      <ApiContext.Provider value={{ ...base, ...over }}>
        <ShellContext.Provider value={shell}>
          <Probe />
        </ShellContext.Provider>
      </ApiContext.Provider>,
    );
  });
  return { reg, openGame, go, base };
}

const row = (key: string, covers: string[]) => ({ key, title: `Session ${key}`, covers, sides: [], chip: null, suggest_merge: false, diff: "They differ.", keeps: null, can_merge: true, merge_label: "Merge", keep_label: "Keep both", remove: null, offline: null });

describe("useDeviceInbox", () => {
  it("opens a one-game decision on that game's card", async () => {
    const twins = { heading: "Needs your decision", rows: [row("a", ["1030300"])] } as unknown as DecisionsView;
    const { reg, openGame } = await mount({ getSessionTwins: () => Promise.resolve(twins) });
    const item = reg.snapshot().find((i) => i.id === "twin:a")!;
    expect(item.title).toBe("Session a");
    await act(async () => item.actions[0]!.run());
    expect(openGame).toHaveBeenCalledWith("1030300");
  });

  it("does not open a card for a decision about two games", async () => {
    const twins = { heading: "Needs your decision", rows: [row("b", ["1", "2"])] } as unknown as DecisionsView;
    const { reg, openGame } = await mount({ getSessionTwins: () => Promise.resolve(twins) });
    await act(async () => reg.snapshot().find((i) => i.id === "twin:b")!.actions[0]!.run());
    expect(openGame).not.toHaveBeenCalled();
  });

  it("shows how to fix a device clock in place", async () => {
    const { reg } = await mount({});
    const clock = reg.snapshot().find((i) => i.id.startsWith("clock:"))!;
    expect(clock.sub).toContain("ahead");
    await act(async () => clock.actions[0]!.run());
    const after = reg.snapshot().find((i) => i.id === clock.id)!;
    expect(after.sub).toContain("Set time automatically");
    expect(after.actions).toHaveLength(0);
  });

  it("sends a missing sync folder to the Sync screen", async () => {
    const base = fixtureApi();
    const status = await base.getSyncStatus();
    const { reg, go } = await mount({ getSyncStatus: () => Promise.resolve({ ...status, ways: { ...status.ways, folder: { ...status.ways.folder!, notice: { title: "The folder is missing", text: "Reconnect the drive or choose the folder again." } } } }) });
    const item = reg.snapshot().find((i) => i.id === "sync-folder")!;
    await act(async () => item.actions[0]!.run());
    expect(peekSection()).toBe("sync");
    expect(go).toHaveBeenCalledWith("settings");
    wantSection(null);
    takeSection();
  });
});
