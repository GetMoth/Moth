import { render, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastContext } from "../../components/toast-context";
import { ShellProvider } from "../../shell/ShellProvider";
import { ExperimentalConnectDialog } from "./ExperimentalRows";

function host(api: MothApi, toast: (m: string) => void, children: React.ReactNode) {
  return render(
    <ApiContext.Provider value={api}>
      <ToastContext.Provider value={toast}>
        <ShellProvider initialScreen="tonight" captureKeys={false}>
          {children}
        </ShellProvider>
      </ToastContext.Provider>
    </ApiContext.Provider>,
  );
}

const boom = () => Promise.reject(new Error("load failed"));

describe("ExperimentalConnectDialog", () => {
  it("toasts and closes when its load fails", async () => {
    const toast = vi.fn();
    const onClose = vi.fn();
    host({ ...fixtureApi(), getConnectCopy: boom }, toast, <ExperimentalConnectDialog id="nintendo" onClose={onClose} onConnected={vi.fn()} />);
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(toast).toHaveBeenCalled();
  });
});
