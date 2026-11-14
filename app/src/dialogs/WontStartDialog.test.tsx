import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import type { LaunchFailure } from "../bindings/LaunchFailure";
import type { PlayResult } from "../bindings/PlayResult";
import type { UmuHelp } from "../bindings/UmuHelp";
import { ToastContext } from "../components/toast-context";
import { ShellProvider } from "../shell/ShellProvider";
import { UmuDialog, WindowsSupportDialog } from "./UmuDialog";
import { WontStartDialog } from "./WontStartDialog";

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

const failure: LaunchFailure = {
  appid: "local:hades",
  name: "Hades",
  reason: "Proton couldn't set up this game.",
  cause: "broken_prefix",
  fixes: [
    { kind: "try_again", label: "Try again", sub: null, url: null, proton: null },
    { kind: "start_fresh", label: "Start fresh", sub: "Moves this game's Proton files aside.", url: null, proton: null },
    { kind: "another_proton", label: "Try GE-Proton9-20", sub: null, url: null, proton: "/c/GE-Proton9-20" },
    { kind: "use_timer", label: "Use a timer instead", sub: null, url: null, proton: null },
  ],
};

describe("When a game won't start", () => {
  it("says why, offers the best fix first and folds the rest", async () => {
    const user = userEvent.setup();
    const playWithProton = vi.fn(fixtureApi().playWithProton);
    const onClose = vi.fn();
    wrap({ ...fixtureApi(), playWithProton }, vi.fn(), <WontStartDialog failure={failure} onClose={onClose} />);
    expect(screen.getByText("Proton couldn't set up this game.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Try again" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Start fresh" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Other fixes" }));
    await user.click(screen.getByRole("button", { name: "Try GE-Proton9-20" }));
    await waitFor(() => expect(playWithProton).toHaveBeenCalledWith("local:hades", "/c/GE-Proton9-20"));
    expect(onClose).toHaveBeenCalled();
  });

  it("start fresh moves the Proton files aside, offers undo and starts again", async () => {
    const user = userEvent.setup();
    const api = fixtureApi();
    const startFresh = vi.fn(api.startFresh);
    const play = vi.fn(api.play);
    const toast = vi.fn();
    wrap({ ...api, startFresh, play }, toast, <WontStartDialog failure={failure} onClose={vi.fn()} />);
    await user.click(screen.getByRole("button", { name: "Other fixes" }));
    await user.click(screen.getByRole("button", { name: "Start fresh" }));
    await waitFor(() => expect(play).toHaveBeenCalledWith("local:hades", true));
    expect(startFresh).toHaveBeenCalledWith("local:hades");
    expect(toast.mock.calls[0]?.[1]).toHaveProperty("undo");
  });

  it("the umu card gives this system's command and checks again", async () => {
    const user = userEvent.setup();
    const help = await fixtureApi().getUmuHelp();
    const toast = vi.fn();
    const onClose = vi.fn();
    wrap(fixtureApi(), toast, <UmuDialog help={help} onClose={onClose} />);
    expect(screen.getByText("sudo pacman -S umu-launcher")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Check again" }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    const noCommand: UmuHelp = { ...help, command: null, link: "https://github.com/Open-Wine-Components/umu-launcher/releases" };
    const openUmuPage = vi.fn(() => Promise.resolve());
    wrap({ ...fixtureApi(), openUmuPage }, vi.fn(), <UmuDialog help={noCommand} onClose={vi.fn()} />);
    await user.click(screen.getByRole("button", { name: "Get umu-launcher" }));
    expect(openUmuPage).toHaveBeenCalled();
  });

  it("the support check lists each line in plain words", async () => {
    wrap(fixtureApi(), vi.fn(), <WindowsSupportDialog onClose={vi.fn()} />);
    expect(await screen.findByText("Found · 1.4.4")).toBeInTheDocument();
    expect(screen.getByText("Optional, not installed")).toBeInTheDocument();
  });

  const openProton = async (api: MothApi, toast: (...args: unknown[]) => void) => {
    const user = userEvent.setup();
    wrap(api, toast, <WontStartDialog failure={failure} onClose={vi.fn()} />);
    await user.click(screen.getByRole("button", { name: "Other fixes" }));
    await user.click(screen.getByRole("button", { name: "Try GE-Proton9-20" }));
  };
  const answer = (over: Partial<PlayResult>) => ({ launched: true, started: true, timer: false, confirm: null, problem: null, umu: null, message: "", ...over }) as PlayResult;

  it("another Proton says it is starting only when something started", async () => {
    const toast = vi.fn();
    await openProton({ ...fixtureApi(), playWithProton: vi.fn(() => Promise.resolve(answer({}))) }, toast);
    await waitFor(() => expect(toast).toHaveBeenCalledWith("Starting Hades with GE-Proton9-20. Moth keeps it if the game runs."));
  });

  it("another Proton that fails at once shows the problem, not a success toast", async () => {
    const toast = vi.fn();
    const problem = "The program is gone.";
    await openProton({ ...fixtureApi(), playWithProton: vi.fn(() => Promise.resolve(answer({ started: false, launched: false, problem }))) }, toast);
    await waitFor(() => expect(toast).toHaveBeenCalledWith(problem, expect.anything()));
    expect(toast.mock.calls.some((c) => String(c[0]).startsWith("Starting"))).toBe(false);
  });

  it("another Proton that throws says why", async () => {
    const toast = vi.fn();
    await openProton({ ...fixtureApi(), playWithProton: vi.fn(() => Promise.reject(new Error("Proton is gone."))) }, toast);
    await waitFor(() => expect(toast).toHaveBeenCalledWith("Proton is gone."));
    expect(toast.mock.calls.some((c) => String(c[0]).startsWith("Starting"))).toBe(false);
  });

  it("the start-fresh Undo says why when it fails", async () => {
    const user = userEvent.setup();
    const api = fixtureApi();
    const toast = vi.fn();
    wrap({ ...api, undo: vi.fn(() => Promise.reject(new Error("Too late to undo."))) }, toast, <WontStartDialog failure={failure} onClose={vi.fn()} />);
    await user.click(screen.getByRole("button", { name: "Other fixes" }));
    await user.click(screen.getByRole("button", { name: "Start fresh" }));
    await waitFor(() => expect(toast.mock.calls[0]?.[1]).toHaveProperty("undo"));
    (toast.mock.calls[0]?.[1] as { undo: () => void }).undo();
    await waitFor(() => expect(toast).toHaveBeenCalledWith("Too late to undo."));
  });
});
