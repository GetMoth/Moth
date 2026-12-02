import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import type { PlayResult } from "../bindings/PlayResult";
import { ToastContext } from "../components/toast-context";
import { ShellProvider } from "../shell/ShellProvider";
import { StartDialog } from "./StartDialog";

describe("StartDialog", () => {
  it("names the file and folder, and Start answers yes for good", async () => {
    const user = userEvent.setup();
    const play = vi.fn(() => Promise.resolve({ launched: true, started: true, timer: false, confirm: null, problem: null, message: "Starting Celeste Classic. Moth records from now." } as PlayResult));
    const api: MothApi = { ...fixtureApi(), play };
    const toast = vi.fn();
    const onClose = vi.fn();
    render(
      <ApiContext.Provider value={api}>
        <ToastContext.Provider value={toast}>
          <ShellProvider initialScreen="tonight" captureKeys={false}>
            <StartDialog appid="local:x" name="Celeste Classic" file="celeste" folder="/home/m/Games/Celeste" onClose={onClose} />
          </ShellProvider>
        </ToastContext.Provider>
      </ApiContext.Provider>,
    );
    expect(screen.getByRole("dialog", { name: "Start celeste?" })).toBeInTheDocument();
    expect(screen.getByText("Folder: /home/m/Games/Celeste")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Start" }));
    expect(play).toHaveBeenCalledWith("local:x", true);
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(toast).toHaveBeenCalledWith("Starting Celeste Classic. Moth records from now.");
  });

  it("keeps the dialog open and says why when Play fails", async () => {
    const user = userEvent.setup();
    const play = vi.fn(() => Promise.reject(new Error("Moth doesn't know that game.")));
    const api: MothApi = { ...fixtureApi(), play };
    const toast = vi.fn();
    const onClose = vi.fn();
    render(
      <ApiContext.Provider value={api}>
        <ToastContext.Provider value={toast}>
          <ShellProvider initialScreen="tonight" captureKeys={false}>
            <StartDialog appid="local:x" name="Celeste Classic" file="game.sh" folder="/g" onClose={onClose} />
          </ShellProvider>
        </ToastContext.Provider>
      </ApiContext.Provider>,
    );
    await user.click(screen.getByRole("button", { name: "Start" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Moth doesn't know that game.");
    expect(toast).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Start" })).toBeEnabled();
  });
});
