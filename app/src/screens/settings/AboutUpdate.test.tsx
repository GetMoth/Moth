import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { testApi } from "../../testApp";
import { AboutMore } from "./AboutSection";
import { UpdateRows } from "./UpdateRows";
import { requestInstall } from "../../shell/updateRetry";

async function aboutOf(api: ReturnType<typeof fixtureApi>) {
  const view = await api.getSettingsView();
  return view.about;
}

describe("Settings > About", () => {
  it("tells the user when a licence link cannot be opened", async () => {
    const base = fixtureApi();
    const openLink = vi.fn(() => Promise.reject("no browser found"));
    const api = testApi({ openLink });
    const section = await aboutOf(base);
    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <AboutMore section={section} />
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await userEvent.click(screen.getByRole("list", { name: "Licences" }).querySelector("button") as HTMLElement);
    expect(await screen.findByText(/no browser found/)).toBeTruthy();
  });

  it("shows the update labels the backend wrote", async () => {
    const base = fixtureApi();
    const view = await base.getUpdateView();
    const api = testApi({ getUpdateView: () => Promise.resolve({ ...view, check_label: "CHECK-L", auto_check_label: "AUTO-L", auto_check_sub: "AUTO-S" }) });
    const section = await aboutOf(base);
    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <UpdateRows about={section} />
        </ToastProvider>
      </ApiContext.Provider>,
    );
    expect(await screen.findByText("AUTO-S")).toBeTruthy();
    expect(screen.getByRole("button", { name: "CHECK-L" })).toBeTruthy();
    expect(screen.getByText("AUTO-L")).toBeTruthy();
  });
});

describe("UpdateRows failures and restart", () => {
  function mountRows(api: ReturnType<typeof testApi>, about: Awaited<ReturnType<typeof aboutOf>>) {
    return render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <UpdateRows about={about} />
        </ToastProvider>
      </ApiContext.Provider>,
    );
  }

  it("shows a retry when the update view cannot load", async () => {
    const base = fixtureApi();
    const view = await base.getUpdateView();
    const section = await aboutOf(base);
    let calls = 0;
    const api = testApi({ getUpdateView: () => (++calls === 1 ? Promise.reject("offline") : Promise.resolve(view)) });
    mountRows(api, section);
    await screen.findByText(/offline/);
    await userEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByRole("button", { name: view.check_label })).toBeTruthy();
  });

  it("keeps a newer check result when the automatic switch finishes afterwards", async () => {
    const base = fixtureApi();
    const view = await base.getUpdateView();
    const section = await aboutOf(base);
    let finish: () => void = () => {};
    const api = testApi({
      getUpdateView: () => Promise.resolve({ ...view, auto_check: false }),
      setSetting: () => new Promise<never>((r) => (finish = () => r(undefined as never))),
      checkForUpdate: () => Promise.resolve({ ...view, auto_check: false, checked_line: "CHECKED-NOW" }),
    });
    mountRows(api, section);
    await userEvent.click(await screen.findByRole("switch", { name: "Look for updates automatically" }));
    await userEvent.click(screen.getByRole("button", { name: view.check_label }));
    await screen.findByText("CHECKED-NOW");
    await act(async () => finish());
    expect(screen.getByText("CHECKED-NOW")).toBeTruthy();
  });

  it("shows the restart note once an install leaves a restart pending", async () => {
    const base = fixtureApi();
    const view = await base.getUpdateView();
    const section = await aboutOf(base);
    let installed = false;
    const notes = { version: "9.9.9", date: "2026-10-23", summary: "S", changes: ["C"] };
    const available = { ...view, status: "available" as const, install_label: "Update", notes };
    const api = testApi({
      getUpdateView: () => Promise.resolve(installed ? { ...view, status: "restart_pending" as const, install_label: null, sub: "RESTART-NOTE" } : available),
      installUpdate: () => {
        installed = true;
        return Promise.resolve({ toast: "Updated.", quitting: false, restart_pending: true });
      },
    });
    mountRows(api, section);
    await userEvent.click(await screen.findByRole("button", { name: "Update" }));
    await userEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Update" }));
    expect(await screen.findByText("RESTART-NOTE")).toBeTruthy();
  });

  it("keeps the buttons busy while Moth closes for the installer, and an installer error frees them and shows on the row", async () => {
    const base = fixtureApi();
    const view = await base.getUpdateView();
    const section = await aboutOf(base);
    let failed = false;
    let fail: (message: string) => void = () => undefined;
    const api = testApi({
      getUpdateView: () => Promise.resolve({ ...view, status: "available" as const, install_label: "Update", notes: null, sub: failed ? "ERROR-LINE" : "READY-LINE" }),
      installUpdate: () => Promise.resolve({ toast: "Installing the update. Moth closes and starts again when it's done.", quitting: true, restart_pending: false }),
      onUpdateFailed: (cb: (message: string) => void) => ((fail = cb), () => undefined),
    });
    mountRows(api, section);
    await userEvent.click(await screen.findByRole("button", { name: "Update" }));
    expect(await screen.findByText("Installing the update. Moth closes and starts again when it's done.")).toBeTruthy();
    expect((screen.getByRole("button", { name: "Update" }) as HTMLButtonElement).disabled).toBe(true);
    failed = true;
    await act(async () => fail("x"));
    expect(await screen.findByText("ERROR-LINE")).toBeTruthy();
    expect((screen.getByRole("button", { name: "Update" }) as HTMLButtonElement).disabled).toBe(false);
  });

  it("installs at once, without What's new, when a failed-install notice asked for it", async () => {
    const base = fixtureApi();
    const view = await base.getUpdateView();
    const section = await aboutOf(base);
    const installUpdate = vi.fn(() => Promise.resolve({ toast: "STARTED", quitting: true, restart_pending: false }));
    const api = testApi({ getUpdateView: () => Promise.resolve({ ...view, status: "available" as const, install_label: "Update", notes: { version: "9.9.9", date: "2026-10-23", summary: "S", changes: ["C"] } }), installUpdate });
    requestInstall();
    mountRows(api, section);
    expect(await screen.findByText("STARTED")).toBeTruthy();
    expect(installUpdate).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("What's new in this version shows this build's notes even while a newer update with its own notes waits", async () => {
    const base = fixtureApi();
    const view = await base.getUpdateView();
    const section = await aboutOf(base);
    expect(section.notes?.version).toBe("0.1.0");
    const newer = { version: "9.9.9", date: "2026-10-23", summary: "NEWER-SUMMARY", changes: ["C"] };
    const getWhatsNew = vi.fn(() => Promise.resolve(null));
    const api = testApi({ getUpdateView: () => Promise.resolve({ ...view, status: "available" as const, install_label: "Update", notes: newer }), getWhatsNew });
    mountRows(api, section);
    await userEvent.click(await screen.findByRole("button", { name: section.whats_new_label }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("What's new in 0.1.0")).toBeTruthy();
    expect(within(dialog).queryByText("NEWER-SUMMARY")).toBeNull();
    expect(getWhatsNew).not.toHaveBeenCalled();
  });

  it("an update whose notes are empty installs straight from Update, and What's new falls back to the toast when this build has no notes", async () => {
    const base = fixtureApi();
    const view = await base.getUpdateView();
    const section = { ...(await aboutOf(base)), notes: null };
    const installUpdate = vi.fn(() => Promise.resolve({ toast: "INSTALLED", quitting: false, restart_pending: false }));
    const api = testApi({
      getUpdateView: () => Promise.resolve({ ...view, status: "available" as const, install_label: "Update", sub: "SUB-NO-NOTES", notes: null }),
      installUpdate,
    });
    mountRows(api, section);
    await userEvent.click(await screen.findByRole("button", { name: "Update" }));
    expect(installUpdate).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(await screen.findByText("INSTALLED")).toBeTruthy();
    await userEvent.click(screen.getByRole("button", { name: section.whats_new_label }));
    expect(await screen.findByText("This version has no release notes.")).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
