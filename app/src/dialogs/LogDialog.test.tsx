import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import { ToastContext } from "../components/toast-context";
import { ShellProvider } from "../shell/ShellProvider";
import { LogDialog } from "./LogDialog";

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

describe("LogDialog", () => {
  it("toasts and closes when its load fails", async () => {
    const toast = vi.fn();
    const onClose = vi.fn();
    host({ ...fixtureApi(), getLogSessionView: boom }, toast, <LogDialog onClose={onClose} />);
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(toast).toHaveBeenCalledWith(expect.stringContaining("load failed"));
  });

  it("starts on the device the game is played on most, not its store default", async () => {
    const api = fixtureApi();
    const real = await api.getLogSessionView();
    const game = real.games[0]!;
    const view = { ...real, games: real.games.map((g) => (g.appid === game.appid ? { ...g, default_device: "PC", devices: ["Steam Deck", "PC"] } : g)) };
    const onSave = vi.fn(() => Promise.resolve({} as never));
    host({ ...api, getLogSessionView: () => Promise.resolve(view), logSession: onSave }, vi.fn(), <LogDialog appid={game.appid} onClose={vi.fn()} />);
    await userEvent.click(await screen.findByRole("button", { name: /^Log it/ }));
    await waitFor(() => expect(onSave).toHaveBeenCalled());
    expect((onSave.mock.calls[0] as unknown[])[0]).toMatchObject({ device: "Steam Deck" });
  });

  it("names the length and device on the save button on a phone", async () => {
    const was = window.innerWidth;
    Object.defineProperty(window, "innerWidth", { configurable: true, value: 390 });
    try {
      host(fixtureApi(), vi.fn(), <LogDialog appid="1145360" onClose={vi.fn()} />);
      expect(await screen.findByRole("button", { name: /^Save \d+h?( \d+m)? on \w/ })).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Log it" })).toBeNull();
    } finally {
      Object.defineProperty(window, "innerWidth", { configurable: true, value: was });
    }
  });

  it("shows a failed save as an alert in the dialog and stays open", async () => {
    const toast = vi.fn();
    const onClose = vi.fn();
    host({ ...fixtureApi(), logSession: () => Promise.reject(new Error("The library is busy.")) }, toast, <LogDialog appid="1145360" onClose={onClose} />);
    await userEvent.click(await screen.findByRole("button", { name: "Log it" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("The library is busy.");
    expect(onClose).not.toHaveBeenCalled();
    expect(toast).not.toHaveBeenCalled();
  });

  it("resolves an overlapping session inline and resubmits with the chosen option and remember scope", async () => {
    const toast = vi.fn();
    const onClose = vi.fn();
    const onSave = vi.fn()
      .mockResolvedValueOnce({
        toast: "",
        undo: "",
        overlap: {
          id: "overlap:1",
          kind: "overlap",
          title: "Logged time overlaps a recorded session",
          sub: "Your 2h entry overlaps 1h recorded on Steam.",
          options: [
            { id: "gaps", label: "Add only the gaps" },
            { id: "whole", label: "Add the whole time" },
            { id: "none", label: "Don't add it" },
          ],
          offers: [{ scope: "all", label: "For every game" }],
        },
      })
      .mockResolvedValueOnce({ toast: "Logged 1h of Hades.", undo: "tok-1" });
    host({ ...fixtureApi(), logSession: onSave }, toast, <LogDialog appid="1145360" onClose={onClose} />);
    await userEvent.click(await screen.findByRole("button", { name: "Log it" }));
    expect(await screen.findByText("Logged time overlaps a recorded session")).toBeInTheDocument();
    expect(onClose).not.toHaveBeenCalled();
    expect(toast).not.toHaveBeenCalled();
    await userEvent.selectOptions(screen.getByLabelText("Do the same next time?"), "all");
    await userEvent.click(screen.getByRole("button", { name: "Add only the gaps" }));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(onSave).toHaveBeenCalledTimes(2);
    expect(onSave.mock.calls[1]?.[0]).toMatchObject({ overlap_choice: "gaps", overlap_remember: "all" });
  });
});

describe("LogDialog backdrop", () => {
  it("closes on the backdrop only while nothing was changed", async () => {
    const onClose = vi.fn();
    host(fixtureApi(), vi.fn(), <LogDialog onClose={onClose} />);
    await screen.findByRole("group", { name: "How long" });
    const backdrop = document.querySelector(".dialog-backdrop")!;
    await userEvent.type(screen.getByRole("spinbutton", { name: "Minutes" }), "5");
    await userEvent.click(backdrop);
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByRole("group", { name: "Played on" })).toBeInTheDocument();
  });
});
