import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api/context";
import type { MothApi } from "../../api/MothApi";
import { unavailableApi } from "../../api/unavailable";
import { ToastProvider } from "../../components/Toast";
import { ShellContext, type ShellApi } from "../../shell/context";
import { FirstRunGateProvider } from "../../shell/FirstRunGateProvider";
import { OverlayProvider } from "../../shell/overlays";

vi.mock("../firstrun/FirstRun", () => ({ FirstRun: () => <div data-testid="first-run" /> }));

function setup({ seen = false, countMe = true, firstRunDue = false }: { seen?: boolean; countMe?: boolean; firstRunDue?: boolean } = {}) {
  const bumpRevision = vi.fn();
  const api = {
    ...unavailableApi,
    getUpdateView: vi.fn(() => Promise.resolve({ count_me: countMe, count_note_seen: seen })),
    answerCount: vi.fn(() => Promise.resolve()),
    getCountRequest: vi.fn(() => Promise.resolve("https://updates.getmoth.app/v1/count?p=deb")),
  } as unknown as MothApi;
  const shell = { revision: 0, bumpRevision, layers: { register: () => () => {} } } as unknown as ShellApi;
  render(
    <ApiContext.Provider value={api}>
      <ShellContext.Provider value={shell}>
        <FirstRunGateProvider initial={firstRunDue}>
          <ToastProvider>
            <OverlayProvider firstRunDue={firstRunDue}>
              <div />
            </OverlayProvider>
          </ToastProvider>
        </FirstRunGateProvider>
      </ShellContext.Provider>
    </ApiContext.Provider>,
  );
  return { api, bumpRevision };
}

describe("CountDialog in OverlayProvider", () => {
  it("opens when unanswered on launch, reveals what is sent, and Leave me out answers off", async () => {
    const { api, bumpRevision } = setup({ seen: false, countMe: true });
    const dialog = await screen.findByRole("dialog", { name: "Moth's user count" });
    expect(within(dialog).getByText("Moth now counts its users.")).toBeInTheDocument();
    expect(api.answerCount).not.toHaveBeenCalled();
    await userEvent.click(within(dialog).getByRole("button", { name: "See what's sent" }));
    expect(await within(dialog).findByText("Once a day, Moth sends:")).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole("button", { name: "Leave me out" }));
    expect(api.answerCount).toHaveBeenCalledWith(false);
    await vi.waitFor(() => expect(bumpRevision).toHaveBeenCalled());
    expect(screen.queryByRole("dialog", { name: "Moth's user count" })).toBeNull();
  });

  it("Keep me in calls answerCount(true) and closes", async () => {
    const { api, bumpRevision } = setup({ seen: false, countMe: true });
    const dialog = await screen.findByRole("dialog", { name: "Moth's user count" });
    await userEvent.click(within(dialog).getByRole("button", { name: "Keep me in" }));
    expect(api.answerCount).toHaveBeenCalledWith(true);
    await vi.waitFor(() => expect(bumpRevision).toHaveBeenCalled());
    expect(screen.queryByRole("dialog", { name: "Moth's user count" })).toBeNull();
  });

  it("closing without an answer counts nothing", async () => {
    const { api } = setup({ seen: false, countMe: true });
    await screen.findByRole("dialog", { name: "Moth's user count" });
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog", { name: "Moth's user count" })).toBeNull();
    expect(api.answerCount).not.toHaveBeenCalled();
  });

  it("does not show during first run", async () => {
    const { api } = setup({ seen: false, countMe: true, firstRunDue: true });
    await Promise.resolve();
    expect(screen.queryByRole("dialog", { name: "Moth's user count" })).toBeNull();
    expect(api.getUpdateView).not.toHaveBeenCalled();
    expect(api.answerCount).not.toHaveBeenCalled();
  });

  it("does not show once answered or already opted out", async () => {
    const first = setup({ seen: true, countMe: true });
    await vi.waitFor(() => expect(first.api.getUpdateView).toHaveBeenCalled());
    expect(screen.queryByRole("dialog", { name: "Moth's user count" })).toBeNull();
    expect(first.api.answerCount).not.toHaveBeenCalled();

    const second = setup({ seen: false, countMe: false });
    await vi.waitFor(() => expect(second.api.getUpdateView).toHaveBeenCalled());
    expect(screen.queryByRole("dialog", { name: "Moth's user count" })).toBeNull();
    expect(second.api.answerCount).not.toHaveBeenCalled();
  });
});
