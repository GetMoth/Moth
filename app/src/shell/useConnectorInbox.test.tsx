import { act, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../api";
import { unavailableApi } from "../api/unavailable";
import type { ConnectorLine } from "../bindings/ConnectorLine";
import type { SettingsView } from "../bindings/SettingsView";
import { inboxSig, ShellContext, type InboxItem, type ShellApi } from "./context";
import { InboxPanel } from "./Inbox";
import { Registry } from "./store";
import { useConnectorInbox } from "./useConnectorInbox";

const line = (inbox: ConnectorLine["inbox"]): ConnectorLine => ({ state: "changed", icon: "warning-circle", tone: "late", text: "", action: null, sync_now: false, why: null, inbox });

function Probe() {
  useConnectorInbox();
  return null;
}

async function mount(rows: { id: string; line: ConnectorLine }[]) {
  const reg = new Registry<InboxItem>(inboxSig);
  const shell = { inboxItems: reg, go: vi.fn(), revision: 0 } as unknown as ShellApi;
  const view = { stores: { rows } } as unknown as SettingsView;
  await act(async () => {
    render(
      <ApiContext.Provider value={{ ...unavailableApi, getSettingsView: () => Promise.resolve(view) }}>
        <ShellContext.Provider value={shell}>
          <Probe />
        </ShellContext.Provider>
      </ApiContext.Provider>,
    );
  });
  return reg;
}

describe("useConnectorInbox", () => {
  it("raises an item with no button when the line's inbox has no action", async () => {
    const reg = await mount([{ id: "gog", line: line({ title: "Can't read the game list from GOG", sub: "Moth needs an update.", action: null }) }]);
    const [item] = reg.snapshot();
    expect(item?.title).toBe("Can't read the game list from GOG");
    expect(item?.actions).toEqual([]);
    render(<InboxPanel items={reg.snapshot()} />);
    expect(screen.getByText("Moth needs an update.")).toBeInTheDocument();
    expect(screen.queryByRole("button")).toBeNull();
    expect(document.querySelector(".m-inbox-actions")).toBeNull();
  });

  it("keeps the button when the line's inbox has an action", async () => {
    const reg = await mount([{ id: "epic", line: line({ title: "Your Epic login ran out", sub: "", action: { kind: "reconnect", label: "Reconnect" } }) }]);
    expect(reg.snapshot()[0]?.actions.map((a) => a.label)).toEqual(["Reconnect"]);
  });
});
