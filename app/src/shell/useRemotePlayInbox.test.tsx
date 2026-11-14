import { describe, expect, it, vi } from "vitest";
import { act, render } from "@testing-library/react";
import { ApiContext } from "../api";
import { unavailableApi } from "../api/unavailable";
import type { RemotePlayQuestion } from "../bindings/RemotePlayQuestion";
import { Registry } from "./store";
import { inboxSig, ShellContext, type InboxItem, type ShellApi } from "./context";
import { useRemotePlayInbox } from "./useRemotePlayInbox";

function Probe() {
  useRemotePlayInbox();
  return null;
}

const question = (id: number): RemotePlayQuestion => ({
  id,
  title: `Question ${id}`,
  sub: "",
  tag: null,
  recent: [],
  others: [],
  other_label: "Another game…",
  save_label: "Save",
  later_label: "Ask me later",
  discard_label: "Discard",
});

async function mount(questions: RemotePlayQuestion[]) {
  let fire: (id: number | null) => void = () => undefined;
  const openDialog = vi.fn();
  const api = {
    ...unavailableApi,
    getRemotePlayQuestions: () => Promise.resolve(questions),
    onRemotePlayEnded: (cb: (id: number | null) => void) => {
      fire = cb;
      return () => undefined;
    },
  };
  const shell = {
    inboxItems: new Registry<InboxItem>(inboxSig),
    revision: 0,
    bumpRevision: () => undefined,
    openDialog,
    inbox: { open: false, toggle: () => undefined, hide: () => undefined },
  } as unknown as ShellApi;
  await act(async () => {
    render(
      <ApiContext.Provider value={api}>
        <ShellContext.Provider value={shell}>
          <Probe />
        </ShellContext.Provider>
      </ApiContext.Provider>,
    );
  });
  return { openDialog, fire: (id: number | null) => act(async () => fire(id)) };
}

describe("useRemotePlayInbox", () => {
  it("opens the question the ended stream left, not the newest one waiting", async () => {
    const { openDialog, fire } = await mount([question(5), question(9)]);
    await fire(5);
    expect(openDialog).toHaveBeenCalledOnce();
    expect(openDialog).toHaveBeenCalledWith({ kind: "remoteplay", id: 5 });
  });

  it("opens nothing for a stream that was saved to a game, even with an older question waiting", async () => {
    const { openDialog, fire } = await mount([question(3)]);
    await fire(null);
    expect(openDialog).not.toHaveBeenCalled();
  });
});
