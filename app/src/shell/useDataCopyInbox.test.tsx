import { describe, expect, it, vi } from "vitest";
import { act, render, screen } from "@testing-library/react";
import { ApiContext } from "../api";
import { unavailableApi } from "../api/unavailable";
import { ToastProvider } from "../components/Toast";
import { Registry } from "./store";
import { inboxSig, ShellContext, type InboxItem, type ShellApi } from "./context";
import { useDataCopyInbox } from "./useDataCopyInbox";

function Probe() {
  useDataCopyInbox();
  return null;
}

describe("useDataCopyInbox", () => {
  it("offers one dismissible item when data was copied, and clears the marker on dismiss", async () => {
    const dismiss = vi.fn(() => Promise.resolve());
    const api = { ...unavailableApi, getDataCopyNotice: () => Promise.resolve("/old/Moth"), dismissDataCopyNotice: dismiss };
    const reg = new Registry<InboxItem>(inboxSig);
    const shell = { inboxItems: reg } as unknown as ShellApi;
    await act(async () => {
      render(
        <ApiContext.Provider value={api}>
          <ToastProvider>
            <ShellContext.Provider value={shell}>
              <Probe />
            </ShellContext.Provider>
          </ToastProvider>
        </ApiContext.Provider>,
      );
    });
    const item = reg.snapshot()[0]!;
    expect(item.title).toContain("/old/Moth");
    await act(async () => item.actions[0]!.run());
    expect(dismiss).toHaveBeenCalledOnce();
    expect(reg.snapshot()).toHaveLength(0);
  });
});

describe("useDataCopyInbox when dismissing fails", () => {
  it("toasts the error and shows the notice again", async () => {
    const api = { ...unavailableApi, getDataCopyNotice: () => Promise.resolve("/old/Moth"), dismissDataCopyNotice: () => Promise.reject(new Error("Disk is read-only.")) };
    const reg = new Registry<InboxItem>(inboxSig);
    const shell = { inboxItems: reg } as unknown as ShellApi;
    await act(async () => {
      render(
        <ApiContext.Provider value={api}>
          <ToastProvider>
            <ShellContext.Provider value={shell}>
              <Probe />
            </ShellContext.Provider>
          </ToastProvider>
        </ApiContext.Provider>,
      );
    });
    await act(async () => reg.snapshot()[0]!.actions[0]!.run());
    expect(await screen.findByText("Disk is read-only.")).toBeInTheDocument();
    expect(reg.snapshot()).toHaveLength(1);
  });
});
