import { describe, expect, it, vi } from "vitest";
import { act, render } from "@testing-library/react";
import { ApiContext } from "../api";
import { unavailableApi } from "../api/unavailable";
import type { MothApi } from "../api/MothApi";
import { Registry } from "./store";
import { inboxSig, ShellContext, type InboxItem, type ShellApi } from "./context";
import { useChoiceInbox } from "./useChoiceInbox";
import { useUnmatchedInbox } from "./useUnmatchedInbox";
import { ToastProvider } from "../components/Toast";

const cases = [
  { name: "useUnmatchedInbox", hook: useUnmatchedInbox, method: "getUnmatched" as const },
  { name: "useChoiceInbox", hook: useChoiceInbox, method: "getChoiceQuestions" as const },
];

describe.each(cases)("$name reloads", ({ hook, method }) => {
  function setup() {
    const get = vi.fn(() => Promise.resolve({ items: [] }));
    const onDayChanged = vi.fn(() => () => undefined);
    const api = { ...unavailableApi, [method]: get, onDayChanged } as unknown as MothApi;
    const reg = new Registry<InboxItem>(inboxSig);
    const shellFor = (revision: number, open: boolean) => ({ inboxItems: reg, revision, openDialog: vi.fn(), bumpRevision: vi.fn(), inbox: { hide: vi.fn(), open } }) as unknown as ShellApi;
    function Probe() {
      hook();
      return null;
    }
    const tree = (shell: ShellApi) => (
      <ApiContext.Provider value={api}>
        <ShellContext.Provider value={shell}>
          <ToastProvider>
            <Probe />
          </ToastProvider>
        </ShellContext.Provider>
      </ApiContext.Provider>
    );
    return { get, onDayChanged, shellFor, tree };
  }

  it("when the inbox opens, not when it closes", async () => {
    const { get, shellFor, tree } = setup();
    const view = render(tree(shellFor(0, false)));
    await act(async () => undefined);
    expect(get).toHaveBeenCalledTimes(1);
    view.rerender(tree(shellFor(0, true)));
    await act(async () => undefined);
    expect(get).toHaveBeenCalledTimes(2);
    view.rerender(tree(shellFor(0, false)));
    await act(async () => undefined);
    expect(get).toHaveBeenCalledTimes(2);
  });

  it("on a revision bump, without a second listener for the new day", async () => {
    const { get, onDayChanged, shellFor, tree } = setup();
    const view = render(tree(shellFor(0, false)));
    await act(async () => undefined);
    view.rerender(tree(shellFor(1, false)));
    await act(async () => undefined);
    expect(get).toHaveBeenCalledTimes(2);
    expect(onDayChanged).not.toHaveBeenCalled();
  });
});
