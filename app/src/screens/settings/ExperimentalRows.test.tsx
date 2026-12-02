import { fireEvent, render, waitFor } from "@testing-library/react";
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

  it("signs in with Microsoft without a field to paste into once the warning is agreed", async () => {
    const copy = {
      title: "Sign in with Microsoft",
      tag: "Unofficial · Experimental",
      warnings: ["Microsoft doesn't offer this."],
      requirement: null,
      steps: ["Press Sign in with Microsoft."],
      open_label: "",
      open_url: "",
      field_label: "",
      field_placeholder: "",
      agree_label: "I understand this is unofficial and experimental",
      connect_label: "Sign in with Microsoft",
      cancel_label: "Cancel",
    };
    const connect = vi.fn(() => Promise.resolve({ view: { title: "", switch_label: "", switch_sub: "", on: true, rows: [] }, toast: "Xbox connected" }));
    const onConnected = vi.fn();
    const view = host({ ...fixtureApi(), getConnectCopy: () => Promise.resolve(copy), connectExperimental: connect }, vi.fn(), <ExperimentalConnectDialog id="xboxlive" onClose={vi.fn()} onConnected={onConnected} />);
    const submit = await view.findByRole("button", { name: "Sign in with Microsoft" });
    expect(view.queryByRole("textbox")).toBeNull();
    expect(submit).toHaveProperty("disabled", true);
    fireEvent.click(view.getByRole("checkbox"));
    expect(submit).toHaveProperty("disabled", false);
    fireEvent.click(submit);
    await waitFor(() => expect(onConnected).toHaveBeenCalledTimes(1));
    expect(connect).toHaveBeenCalledWith("xboxlive", "");
  });

  it("opens EA's token page and connects with the pasted line", async () => {
    const copy = {
      title: "Connect the EA app",
      tag: "Unofficial · Experimental",
      warnings: ["EA doesn't offer this."],
      requirement: null,
      steps: ["Sign in on ea.com in your browser."],
      open_label: "Open EA's token page",
      open_url: "https://accounts.ea.com/connect/auth",
      field_label: "EA's token",
      field_placeholder: '{"access_token":"…"}',
      agree_label: "I understand this is unofficial and experimental",
      connect_label: "Connect",
      cancel_label: "Cancel",
    };
    const openPage = vi.fn(() => Promise.resolve());
    const connect = vi.fn(() => Promise.resolve({ view: { title: "", switch_label: "", switch_sub: "", on: true, rows: [] }, toast: "EA app connected" }));
    const onConnected = vi.fn();
    const view = host({ ...fixtureApi(), getConnectCopy: () => Promise.resolve(copy), openConnectorPage: openPage, connectExperimental: connect }, vi.fn(), <ExperimentalConnectDialog id="ea" onClose={vi.fn()} onConnected={onConnected} />);
    fireEvent.click(await view.findByRole("button", { name: "Open EA's token page" }));
    expect(openPage).toHaveBeenCalledWith("ea");
    fireEvent.change(view.getByRole("textbox"), { target: { value: ' {"access_token":"T"} ' } });
    fireEvent.click(view.getByRole("checkbox"));
    fireEvent.click(view.getByRole("button", { name: "Connect" }));
    await waitFor(() => expect(onConnected).toHaveBeenCalledTimes(1));
    expect(connect).toHaveBeenCalledWith("ea", '{"access_token":"T"}');
  });
});
