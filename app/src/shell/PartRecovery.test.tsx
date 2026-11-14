import { act, render, screen } from "@testing-library/react";
import { useEffect } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { unavailableApi } from "../api/unavailable";
import { ToastProvider } from "../components/Toast";
import { useShell, type ShellApi } from "./context";
import { LiveProvider } from "./LiveProvider";
import { Shell } from "./Shell";
import { ShellProvider } from "./ShellProvider";

const crash = vi.hoisted(() => ({ on: true }));

vi.mock("../screens/card/GameSheet", async () => {
  const { useShell } = await import("./context");
  return {
    GameSheet: () => {
      const { game } = useShell();
      if (game !== null && crash.on) throw new Error("sheet boom");
      return game === null ? null : <p>game sheet {game}</p>;
    },
  };
});
vi.mock("../dialogs/Dialogs", async () => {
  const { useShell } = await import("./context");
  return {
    Dialogs: () => {
      const { dialog } = useShell();
      if (dialog !== null && crash.on) throw new Error("dialog boom");
      return dialog === null ? null : <p>dialog {dialog.kind}</p>;
    },
  };
});
vi.mock("../screens/rewind/Rewind", async () => {
  const { useShell } = await import("./context");
  return {
    Rewind: () => {
      const { rewindScope } = useShell();
      if (rewindScope !== null && crash.on) throw new Error("rewind boom");
      return rewindScope === null ? null : <p>rewind open</p>;
    },
  };
});

const recordProblem = vi.fn(() => Promise.resolve());
const api: MothApi = { ...unavailableApi, platform: "test", recordProblem, getLiveStatus: () => Promise.reject(new Error("No backend.")) };

const held: { current: ShellApi | null } = { current: null };
const shellNow = () => held.current!;
function Grab() {
  const api = useShell();
  useEffect(() => {
    held.current = api;
  });
  return null;
}

function renderShell() {
  return render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider>
          <LiveProvider>
            <Shell showSplash={false}>
              <Grab />
              <p>main content</p>
            </Shell>
          </LiveProvider>
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
}

const mainUsable = () => {
  const main = screen.getByText("main content").closest("main");
  expect(main).not.toHaveAttribute("inert");
  expect(document.querySelector(".m-shell")).not.toHaveAttribute("data-under-rewind");
  expect(document.querySelector(".m-shell")).not.toHaveAttribute("data-sheet");
};

describe("a crashing shell part releases what owns it", () => {
  beforeEach(() => {
    crash.on = true;
    recordProblem.mockClear();
    vi.spyOn(console, "error").mockImplementation(() => undefined);
  });

  it("Rewind: the page is not left inert or hidden, and Rewind opens again", () => {
    renderShell();
    act(() => shellNow().openRewind({ kind: "year", year: 2026 }));
    expect(recordProblem).toHaveBeenCalledWith(expect.stringMatching(/^rewind failed/), expect.any(String));
    expect(shellNow().rewindScope).toBeNull();
    mainUsable();
    crash.on = false;
    act(() => shellNow().openRewind({ kind: "year", year: 2026 }));
    expect(screen.getByText("rewind open")).toBeInTheDocument();
  });

  it("game sheet: the card state is cleared and a later card opens", () => {
    renderShell();
    act(() => shellNow().openGame("620"));
    expect(shellNow().game).toBeNull();
    mainUsable();
    crash.on = false;
    act(() => shellNow().openGame("620"));
    expect(screen.getByText("game sheet 620")).toBeInTheDocument();
  });

  it("dialogs: the open dialog is cleared and a later dialog opens", () => {
    renderShell();
    act(() => shellNow().openDialog({ kind: "shortcuts" }));
    expect(shellNow().dialog).toBeNull();
    mainUsable();
    crash.on = false;
    act(() => shellNow().openDialog({ kind: "shortcuts" }));
    expect(screen.getByText("dialog shortcuts")).toBeInTheDocument();
  });
});
