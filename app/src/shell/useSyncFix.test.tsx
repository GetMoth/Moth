import { renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import type { SyncFailureView } from "../bindings/SyncFailureView";
import type { SyncFixAction } from "../bindings/SyncFixAction";
import { ToastContext } from "../components/toast-context";
import { ShellProvider } from "./ShellProvider";
import { useSyncFix } from "./useSyncFix";

const failure = (action: SyncFixAction, device: string | null = "db"): SyncFailureView => ({ step: "receive", reason: "file_damaged", via: "folder", via_label: "Folder", device, detail: null, chip: { label: "Couldn't receive", tone: "late" }, text: "The other device's file is damaged.", fix: { action, label: "Fix" } });

function hook(api: Partial<MothApi>, toast = vi.fn(), onPair?: () => void) {
  const wrapper = ({ children }: { children: ReactNode }) => (
    <ApiContext.Provider value={{ ...fixtureApi(), ...api }}>
      <ToastContext.Provider value={toast}>
        <ShellProvider initialScreen="tonight" captureKeys={false}>
          {children}
        </ShellProvider>
      </ToastContext.Provider>
    </ApiContext.Provider>
  );
  return renderHook(() => useSyncFix(onPair), { wrapper }).result.current;
}

describe("useSyncFix", () => {
  it("each next step calls its own action", async () => {
    const api = { pickSyncFolder: vi.fn(() => fixtureApi().getSyncView()), syncDevicesNow: vi.fn(() => fixtureApi().syncDevicesNow()), connectDrive: vi.fn(() => fixtureApi().getSyncView()) };
    const fix = hook(api);
    fix.run(failure("pick_folder"));
    fix.run(failure("sync_again"));
    fix.run(failure("sign_in"));
    await waitFor(() => expect(api.connectDrive).toHaveBeenCalled());
    expect(api.pickSyncFolder).toHaveBeenCalledTimes(1);
    expect(api.syncDevicesNow).toHaveBeenCalledTimes(1);
    expect(fix.icon(failure("ask_resend"))).toBe("arrow-counter-clockwise");
  });

  it("asks the named device to send again and shows Moth's answer", async () => {
    const toast = vi.fn();
    const askSyncResend = vi.fn(() => Promise.resolve("Asked Mira's phone to send again. Moth syncs when it answers."));
    hook({ askSyncResend }, toast).run(failure("ask_resend"));
    await waitFor(() => expect(toast).toHaveBeenCalledWith("Asked Mira's phone to send again. Moth syncs when it answers."));
    expect(askSyncResend).toHaveBeenCalledWith("db");
  });

  it("a step that fails says why", async () => {
    const toast = vi.fn();
    hook({ askSyncResend: () => Promise.reject(new Error("Choose a sync folder first.")) }, toast).run(failure("ask_resend"));
    await waitFor(() => expect(toast).toHaveBeenCalledWith("Choose a sync folder first."));
  });

  it("Pair again opens pairing where the page offers it", () => {
    const onPair = vi.fn();
    hook({}, vi.fn(), onPair).run(failure("pair_again"));
    expect(onPair).toHaveBeenCalledTimes(1);
  });
});
