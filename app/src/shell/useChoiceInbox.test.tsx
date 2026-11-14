import { describe, expect, it, vi } from "vitest";
import { act, render } from "@testing-library/react";
import { ApiContext } from "../api";
import { choicesFixture } from "../api/fixtureChoices";
import { unavailableApi } from "../api/unavailable";
import { Registry } from "./store";
import { inboxSig, ShellContext, type InboxItem, type ShellApi } from "./context";
import { useChoiceInbox } from "./useChoiceInbox";

function Probe() {
  useChoiceInbox();
  return null;
}

describe("useChoiceInbox", () => {
  it("offers one item per open question with one action per answer, and an answer opens the remember step", async () => {
    const api = { ...unavailableApi, ...choicesFixture() };
    const reg = new Registry<InboxItem>(inboxSig);
    const openDialog = vi.fn();
    const hide = vi.fn();
    const shell = { inboxItems: reg, revision: 0, openDialog, inbox: { hide, open: false } } as unknown as ShellApi;
    await act(async () => {
      render(
        <ApiContext.Provider value={api}>
          <ShellContext.Provider value={shell}>
            <Probe />
          </ShellContext.Provider>
        </ApiContext.Provider>,
      );
    });
    const [item] = reg.snapshot();
    expect(item!.actions.map((a) => a.label)).toEqual(["Hades", "Tunic"]);
    await act(async () => item!.actions[1]!.run());
    expect(openDialog).toHaveBeenCalledWith({ kind: "remember", id: "several_running:fixture", option: "local:tunic" });
    expect(hide).toHaveBeenCalled();
  });

  it("shows a Couldn't check row instead of all clear when loading fails, and Try again reloads", async () => {
    const getChoiceQuestions = vi.fn().mockRejectedValueOnce(new Error("offline")).mockResolvedValue({ items: [] });
    const api = { ...unavailableApi, ...choicesFixture(), getChoiceQuestions };
    const reg = new Registry<InboxItem>(inboxSig);
    const shell = { inboxItems: reg, revision: 0, openDialog: vi.fn(), inbox: { hide: vi.fn(), open: false } } as unknown as ShellApi;
    await act(async () => {
      render(
        <ApiContext.Provider value={api}>
          <ShellContext.Provider value={shell}>
            <Probe />
          </ShellContext.Provider>
        </ApiContext.Provider>,
      );
    });
    const [row] = reg.snapshot();
    expect(row!.kind).toBe("Couldn't check");
    expect(row!.info).toBe(true);
    await act(async () => row!.actions[0]!.run());
    expect(getChoiceQuestions).toHaveBeenCalledTimes(2);
    expect(reg.snapshot()).toEqual([]);
  });
});
