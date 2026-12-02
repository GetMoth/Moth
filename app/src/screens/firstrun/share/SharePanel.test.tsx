import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../../api";
import { fixtureApi } from "../../../api/fixture";
import { ToastProvider } from "../../../components/Toast";
import { ShellProvider } from "../../../shell/ShellProvider";
import { SharePanel } from "./SharePanel";

vi.mock("./card", async (orig) => ({ ...(await orig<typeof import("./card")>()), renderFirstRunImage: () => Promise.resolve(new Blob(["png"])) }));

async function mount(saved: boolean) {
  const real = window.location;
  Object.defineProperty(window, "location", { value: { ...real, search: "?firstrun=usual" }, configurable: true });
  const base = fixtureApi();
  const view = await base.getFirstRunView();
  Object.defineProperty(window, "location", { value: real, configurable: true });
  const api: MothApi = { ...base, saveShareImage: vi.fn(() => Promise.resolve({ saved } as Awaited<ReturnType<MothApi["saveShareImage"]>>)) };
  const onClose = vi.fn();
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider initialScreen="tonight" captureKeys={false}>
          <SharePanel view={view} who={{ name: "Mira", handle: "mira.plays" }} onClose={onClose} />
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
  return { api, onClose, label: view.reveal!.share!.save_label };
}

describe("first-run SharePanel save", () => {
  it("closes after the image is saved", async () => {
    const { onClose, label } = await mount(true);
    await userEvent.click(screen.getByRole("button", { name: label }));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
  });

  it("stays open when the Save dialog is cancelled", async () => {
    const { api, onClose, label } = await mount(false);
    await userEvent.click(screen.getByRole("button", { name: label }));
    await waitFor(() => expect(api.saveShareImage).toHaveBeenCalled());
    await new Promise((r) => setTimeout(r, 10));
    expect(onClose).not.toHaveBeenCalled();
  });
});
