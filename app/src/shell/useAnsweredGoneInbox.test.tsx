import { describe, expect, it, vi } from "vitest";
import { act, render, screen } from "@testing-library/react";
import { useState } from "react";
import { ApiContext } from "../api";
import { unavailableApi } from "../api/unavailable";
import type { MothApi } from "../api/MothApi";
import type { PlacementGroup } from "../bindings/PlacementGroup";
import type { UnmatchedItem } from "../bindings/UnmatchedItem";
import { ToastProvider } from "../components/Toast";
import { Registry } from "./store";
import { inboxSig, ShellContext, type InboxItem, type ShellApi } from "./context";
import { usePlacementInbox } from "./usePlacementInbox";
import { useUnmatchedInbox } from "./useUnmatchedInbox";

function Probe() {
  useUnmatchedInbox();
  usePlacementInbox();
  return null;
}

/** A shell whose revision really changes, so the lists read again after a bump. */
function Shell({ reg, api }: { reg: Registry<InboxItem>; api: MothApi }) {
  const [revision, setRevision] = useState(0);
  const shell = {
    inboxItems: reg,
    revision,
    bumpRevision: () => setRevision((r) => r + 1),
    openDialog: vi.fn(),
    inbox: { open: false, toggle: () => undefined, hide: () => undefined },
  } as unknown as ShellApi;
  return (
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellContext.Provider value={shell}>
          <Probe />
        </ShellContext.Provider>
      </ToastProvider>
    </ApiContext.Provider>
  );
}

const program: UnmatchedItem = { id: "p1", name: "cool.exe", title: "Moth saw cool.exe running for 2h. Which game is it?", sub: "C:/Games", add_label: "Add", ignore_label: "Ignore" };
const group: PlacementGroup = { key: "steam:1", store: "Steam", title: "Steam hours to place", interval_label: "", questions: [] };

describe("Notifications after an answer to something already gone", () => {
  it("toasts why and reads the lists again, so the stale items disappear", async () => {
    const reg = new Registry<InboxItem>(inboxSig);
    const unmatched = [{ items: [program] }, { items: [] }];
    const placements = [{ groups: [group], pending: 1, notes: [] }, { groups: [group], pending: 1, notes: [] }, { groups: [], pending: 0, notes: [] }];
    const api = {
      ...unavailableApi,
      onDayChanged: () => () => undefined,
      getUnmatched: vi.fn(() => Promise.resolve(unmatched.shift() ?? { items: [] })),
      getPendingPlacements: vi.fn(() => Promise.resolve(placements.shift() ?? { groups: [], pending: 0, notes: [] })),
      ignoreUnmatched: vi.fn(() => Promise.reject(new Error("That program was already added or ignored."))),
      placeAllSuggested: vi.fn(() => Promise.reject(new Error("That question was already answered, or the hours changed."))),
    } as unknown as MothApi;
    await act(async () => {
      render(<Shell reg={reg} api={api} />);
    });
    expect(reg.snapshot().map((i) => i.id).sort()).toEqual(["placement:steam:1", "unmatched:p1"]);

    await act(async () => reg.snapshot().find((i) => i.id === "unmatched:p1")?.actions.find((a) => a.id === "ignore")?.run());
    expect(await screen.findByText("That program was already added or ignored.")).toBeInTheDocument();
    expect(reg.snapshot().map((i) => i.id)).toEqual(["placement:steam:1"]);

    await act(async () => reg.snapshot().find((i) => i.id === "placement:steam:1")?.actions.find((a) => a.id === "suggested")?.run());
    expect(await screen.findByText("That question was already answered, or the hours changed.")).toBeInTheDocument();
    expect(reg.snapshot()).toHaveLength(0);
  });
});
