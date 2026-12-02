import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastContext } from "../../components/toast-context";
import { ShellProvider } from "../../shell/ShellProvider";
import { SaveBackupRows } from "../settings/SaveBackupRows";
import { SaveBackups } from "./SaveBackups";

function wrap(api: MothApi, toast: (...args: unknown[]) => void, children: React.ReactNode) {
  return render(
    <ApiContext.Provider value={api}>
      <ToastContext.Provider value={toast}>
        <ShellProvider initialScreen="library" captureKeys={false}>
          {children}
        </ShellProvider>
      </ToastContext.Provider>
    </ApiContext.Provider>,
  );
}

describe("Save backups (G7)", () => {
  it("shows the last backup on the card and backs up now", async () => {
    const user = userEvent.setup();
    const api = fixtureApi();
    const backUpSavesNow = vi.fn(api.backUpSavesNow);
    const toast = vi.fn();
    wrap({ ...api, backUpSavesNow }, toast, <SaveBackups appid="620" />);
    expect(await screen.findByText("Saves backed up 3 h ago")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Back up now" }));
    await waitFor(() => expect(backUpSavesNow).toHaveBeenCalledWith("620"));
    expect(await screen.findByText("Saves backed up just now")).toBeInTheDocument();
    expect(toast).toHaveBeenCalledWith("Saves backed up.");
    expect(screen.getByRole("button", { name: "Open backup folder" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Restore in Ludusavi" })).toBeInTheDocument();
  });

  it("shows nothing on the card without Ludusavi", async () => {
    const api = fixtureApi();
    const getSaveBackup = vi.fn(() => Promise.resolve(null));
    const { container } = wrap({ ...api, getSaveBackup }, vi.fn(), <SaveBackups appid="620" />);
    await waitFor(() => expect(getSaveBackup).toHaveBeenCalled());
    expect(container.querySelector("[data-testid=save-backups]")).toBeNull();
  });

  it("turns the switch on in Settings, and links to Ludusavi's page while it is missing", async () => {
    const user = userEvent.setup();
    const api = fixtureApi();
    const setSaveBackups = vi.fn(api.setSaveBackups);
    const toast = vi.fn();
    const first = wrap({ ...api, setSaveBackups }, toast, <SaveBackupRows />);
    await user.click(await screen.findByRole("switch", { name: "Back up saves after playing" }));
    await waitFor(() => expect(setSaveBackups).toHaveBeenCalledWith(true));
    expect(toast).toHaveBeenCalledWith("Back up saves after playing turned on.");
    first.unmount();

    const missing = await api.getSaveBackupSettings();
    const getSaveBackupSettings = () => Promise.resolve(missing && { ...missing, found: false, status: "Ludusavi isn't found on this computer.", page_label: "Ludusavi's page" });
    const openLudusaviPage = vi.fn(() => Promise.resolve());
    wrap({ ...api, getSaveBackupSettings, openLudusaviPage }, toast, <SaveBackupRows />);
    await user.click(await screen.findByRole("button", { name: "Ludusavi's page" }));
    expect(openLudusaviPage).toHaveBeenCalled();
    expect(screen.queryByRole("switch")).toBeNull();
  });
});
