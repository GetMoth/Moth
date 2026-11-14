import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import type { PlayResult } from "../bindings/PlayResult";
import { ToastContext } from "../components/toast-context";
import { HowItStarts } from "../screens/card/HowItStarts";
import { MoreMenu } from "../screens/card/MoreMenu";
import type { CardMutations } from "../screens/card/useCardMutations";
import { ShellProvider } from "../shell/ShellProvider";
import { Dialogs } from "./Dialogs";
import { HowItStartsDialog } from "./HowItStartsDialog";

function wrap(api: MothApi, toast = vi.fn(), children: React.ReactNode) {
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

describe("How it starts", () => {
  it("shows the line, and Change only for games Moth starts itself", async () => {
    const user = userEvent.setup();
    const api = fixtureApi();
    const steam = wrap(api, vi.fn(), <HowItStarts appid="1145360" name="Hades" />);
    expect(await screen.findByText("Opens in Steam.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Change" })).toBeNull();
    steam.unmount();

    wrap(api, vi.fn(), <><HowItStarts appid="local:celeste" name="Celeste" /><Dialogs /></>);
    expect(await screen.findByText("Starts game.x86_64 directly.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Change" }));
    expect(await screen.findByRole("dialog", { name: /How it starts/ })).toBeInTheDocument();
  });

  it("saves the chosen program and arguments with Undo, or saves and starts", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const setLaunchProgram = vi.fn(base.setLaunchProgram);
    const play = vi.fn(() => Promise.resolve({ launched: true, started: true, timer: false, confirm: null, problem: null } as PlayResult));
    const api: MothApi = { ...base, setLaunchProgram, play };
    const toast = vi.fn();
    const onClose = vi.fn();
    const view = wrap(api, toast, <HowItStartsDialog appid="local:celeste" name="Celeste" onClose={onClose} />);
    await user.click(await screen.findByRole("radio", { name: "start.sh" }));
    await user.type(screen.getByLabelText("Arguments"), "-windowed");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(setLaunchProgram).toHaveBeenCalledWith("local:celeste", "/home/mira/Games/celeste/start.sh", "-windowed");
    await waitFor(() => expect(toast).toHaveBeenCalledWith("Play starts start.sh now.", expect.objectContaining({ undo: expect.any(Function) })));
    view.unmount();

    wrap({ ...fixtureApi(), play }, toast, <HowItStartsDialog appid="local:celeste" name="Celeste" onClose={onClose} />);
    expect(await screen.findByRole("radio", { name: /^game\.x86_64/ })).toBeChecked();
    await user.click(screen.getByRole("button", { name: "Save and start" }));
    await waitFor(() => expect(play).toHaveBeenCalledWith("local:celeste", undefined));
  });

  it("hands uninstalling to whatever installed the game and opens its folder", async () => {
    const user = userEvent.setup();
    const toast = vi.fn();
    const openInstallFolder = vi.fn(() => Promise.resolve());
    wrap({ ...fixtureApi(), openInstallFolder }, toast, <MoreMenu appid="1145360" name="Hades" hidden={false} wishlist={false} scope="card" mutations={{} as CardMutations} onAddCloud={vi.fn()} />);
    await user.click(await screen.findByRole("button", { name: "More" }));
    expect(await screen.findByRole("menuitem", { name: "Show in store" })).toBeInTheDocument();
    await user.click(screen.getByRole("menuitem", { name: "Open install folder" }));
    expect(openInstallFolder).toHaveBeenCalledWith("1145360");
    await user.click(screen.getByRole("button", { name: "More" }));
    await user.click(await screen.findByRole("menuitem", { name: "Uninstall…" }));
    await waitFor(() => expect(toast).toHaveBeenCalledWith("Steam asks before it removes the game."));
  });

  it("an emulated game chooses its own emulator or follows its system's", async () => {
    const user = userEvent.setup();
    const api = fixtureApi();
    const setEmuGameEmulator = vi.fn(api.setEmuGameEmulator);
    const toast = vi.fn();
    wrap({ ...api, setEmuGameEmulator }, toast, <HowItStartsDialog appid="emu:ps1:ff7" name="Final Fantasy VII" onClose={vi.fn()} />);
    expect(await screen.findByRole("radio", { name: "Like the other PlayStation games" })).toBeChecked();
    await user.click(screen.getByRole("radio", { name: "RetroArch" }));
    await user.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(setEmuGameEmulator).toHaveBeenCalledWith("emu:ps1:ff7", "retroarch"));
    expect(toast).toHaveBeenCalledWith("This game starts in RetroArch now.");
  });
});

describe("How it starts emulator save and start", () => {
  it("a failing start after the save is toasted, not lost on a closed dialog", async () => {
    const user = userEvent.setup();
    const api = fixtureApi();
    const play = vi.fn(() => Promise.reject(new Error("Could not start.")));
    const toast = vi.fn();
    const onClose = vi.fn();
    wrap({ ...api, play } as MothApi, toast, <HowItStartsDialog appid="emu:ps1:ff7" name="Final Fantasy VII" onClose={onClose} />);
    await user.click(await screen.findByRole("radio", { name: "RetroArch" }));
    await user.click(screen.getByRole("button", { name: /Save and start/ }));
    await waitFor(() => expect(toast).toHaveBeenCalledWith("Could not start."));
    expect(onClose).toHaveBeenCalled();
  });
});

describe("How it starts saves as one step", () => {
  const advancedView = async (api: MothApi, program: string | null = "/home/mira/Games/celeste/game.x86_64"): Promise<MothApi> => {
    const base = await api.getLaunchSetup("local:celeste");
    const view = {
      ...base,
      program,
      advanced: { title: "Advanced", env_label: "Variables", env_hint: "NAME=value", env: "", proton_label: "Proton", default_proton: "Default", protons: [{ name: "GE-Proton9", path: "/p/ge" }], proton: null },
    };
    return { ...api, getLaunchSetup: () => Promise.resolve(view) };
  };
  const change = async (api: MothApi, undo: string, toast: string) => ({ ...(await api.setLaunchProgram("local:celeste", "/x", "")), undo, toast });

  const setup = async (over: Partial<MothApi>, program?: string | null) => {
    const base = fixtureApi();
    const api = await advancedView({ ...base, ...over }, program);
    const toast = vi.fn();
    const onClose = vi.fn();
    wrap(api, toast, <HowItStartsDialog appid="local:celeste" name="Celeste" onClose={onClose} />);
    await screen.findByRole("radio", { name: /^game\.x86_64/ });
    return { toast, onClose };
  };

  it("saves nothing when the advanced lines are invalid", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const setLaunchProgram = vi.fn(async () => change(base, "p", "Program saved."));
    const setLaunchAdvanced = vi.fn(() => Promise.reject(new Error("Line 1 isn't NAME=value.")));
    const { toast, onClose } = await setup({ setLaunchProgram, setLaunchAdvanced });
    await user.click(screen.getByRole("radio", { name: "start.sh" }));
    await user.type(screen.getByPlaceholderText("DXVK_HUD=fps"), "lower=1");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Line 1 isn't NAME=value.");
    expect(setLaunchProgram).not.toHaveBeenCalled();
    expect(toast).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Save" })).toBeEnabled();
  });

  it("asks once before saving a variable that loads other code, then saves it", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const setLaunchProgram = vi.fn(async () => change(base, "p", "Program saved."));
    const setLaunchAdvanced = vi.fn(async () => change(base, "advanced-token", "Saved."));
    const checkLaunchEnv = vi.fn(async () => "LD_PRELOAD can make the game load other code.");
    const { onClose } = await setup({ setLaunchProgram, setLaunchAdvanced, checkLaunchEnv });
    await user.click(screen.getByRole("radio", { name: "start.sh" }));
    await user.type(screen.getByPlaceholderText("DXVK_HUD=fps"), "LD_PRELOAD=/tmp/x.so");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Press Save again to keep it.");
    expect(setLaunchAdvanced).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(setLaunchAdvanced).toHaveBeenCalledWith("local:celeste", "LD_PRELOAD=/tmp/x.so", null, true));
  });

  it("one toast, one Undo that reverts both changes", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const setLaunchProgram = vi.fn(async () => change(base, "program-token", "Play starts start.sh now."));
    const setLaunchAdvanced = vi.fn(async () => change(base, "advanced-token", "Saved."));
    const undo = vi.fn((token: string) => (void token, Promise.resolve()));
    const { toast } = await setup({ setLaunchProgram, setLaunchAdvanced, undo });
    await user.click(screen.getByRole("radio", { name: "start.sh" }));
    await user.type(screen.getByPlaceholderText("DXVK_HUD=fps"), "DXVK_HUD=fps");
    await user.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(toast).toHaveBeenCalledTimes(1));
    (toast.mock.calls[0]?.[1] as { undo: () => void }).undo();
    await waitFor(() => expect(undo).toHaveBeenCalledTimes(2));
    expect(undo.mock.calls.map((c) => c[0]).sort()).toEqual(["advanced-token", "program-token"]);
  });

  it("rolls the first change back when the second fails", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const setLaunchProgram = vi.fn(() => Promise.reject(new Error("That program isn't in the game's folder.")));
    const setLaunchAdvanced = vi.fn(async () => change(base, "advanced-token", "Saved."));
    const undo = vi.fn((token: string) => (void token, Promise.resolve()));
    const { toast, onClose } = await setup({ setLaunchProgram, setLaunchAdvanced, undo });
    await user.click(screen.getByRole("radio", { name: "start.sh" }));
    await user.type(screen.getByPlaceholderText("DXVK_HUD=fps"), "DXVK_HUD=fps");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("That program isn't in the game's folder.");
    expect(undo).toHaveBeenCalledWith("advanced-token");
    expect(toast).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
  });

  it("with no program saved yet, a failing advanced step rolls the program back", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const setLaunchProgram = vi.fn(async () => change(base, "program-token", "Play starts start.sh now."));
    const setLaunchAdvanced = vi.fn(() => Promise.reject(new Error("Line 1 isn't NAME=value.")));
    const undo = vi.fn((token: string) => (void token, Promise.resolve()));
    await setup({ setLaunchProgram, setLaunchAdvanced, undo }, null);
    await user.click(screen.getByRole("radio", { name: "start.sh" }));
    await user.type(screen.getByPlaceholderText("DXVK_HUD=fps"), "lower=1");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByRole("alert")).toBeInTheDocument();
    expect(undo).toHaveBeenCalledWith("program-token");
  });

  it("Use what Moth found says why when it fails, and its Undo reports a failure", async () => {
    const user = userEvent.setup();
    const resetLaunchProgram = vi.fn(() => Promise.reject(new Error("The database is locked.")));
    const { toast, onClose } = await setup({ resetLaunchProgram });
    await user.click(screen.getByRole("button", { name: "Use what Moth found" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("The database is locked.");
    expect(toast).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
  });
});
