import { act, render, renderHook, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import { ToastContext } from "../components/toast-context";
import { RecentChanges } from "./RecentChanges";
import { forgetChange, KEEP, rememberChange, resetRecentChanges, useKeepShownTokens, useRecentChanges } from "./recentChangesState";
import { ShellProvider } from "./ShellProvider";

afterEach(() => resetRecentChanges());

function wrap(api: MothApi, toast: (m: string) => void) {
  return ({ children }: { children: ReactNode }) => (
    <ApiContext.Provider value={api}>
      <ToastContext.Provider value={toast}>
        <ShellProvider initialScreen="tonight" captureKeys={false}>
          {children}
        </ShellProvider>
      </ToastContext.Provider>
    </ApiContext.Provider>
  );
}

describe("recent changes", () => {
  it("keeps the newest five changes that came with Undo, newest first", () => {
    const { result } = renderHook(() => useRecentChanges());
    act(() => {
      for (let i = 1; i <= 7; i++) rememberChange(`change ${i}`, [`t${i}`]);
      rememberChange("no undo", []);
    });
    expect(result.current.map((c) => c.text)).toEqual(["change 7", "change 6", "change 5", "change 4", "change 3"]);
    expect(result.current).toHaveLength(KEEP);
  });

  it("tells Moth which tokens it shows, so they stay valid", async () => {
    const keepUndoTokens = vi.fn(() => Promise.resolve());
    renderHook(() => useKeepShownTokens(), { wrapper: wrap({ ...fixtureApi(), keepUndoTokens }, vi.fn()) });
    act(() => void rememberChange("Hid Hades.", ["b", "a"]));
    await waitFor(() => expect(keepUndoTokens).toHaveBeenLastCalledWith(["b", "a"]));
    act(() => forgetChange(1));
  });

  it("Undo takes back that change only and drops its row", async () => {
    const undo = vi.fn(() => Promise.resolve());
    const toast = vi.fn();
    act(() => {
      rememberChange("Hid Hades.", ["h"]);
      rememberChange("Removed Celeste from Queue.", ["c"]);
    });
    render(<RecentChanges />, { wrapper: wrap({ ...fixtureApi(), undo }, toast) });
    expect(screen.getByText("Recent changes")).toBeInTheDocument();
    expect(screen.queryByText(/last five changes/)).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Undo: Hid Hades." }));
    expect(undo).toHaveBeenCalledWith("h");
    expect(undo).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(screen.queryByText("Hid Hades.")).toBeNull());
    expect(toast).toHaveBeenCalledWith("Undone: Hid Hades.");
    expect(screen.getByText("Removed Celeste from Queue.")).toBeInTheDocument();
  });

  it("a failed Undo says why in a toast", async () => {
    const toast = vi.fn();
    act(() => void rememberChange("Hid Hades.", ["gone"]));
    render(<RecentChanges />, { wrapper: wrap({ ...fixtureApi(), undo: () => Promise.reject(new Error("Nothing to undo: that change is too old or was already undone.")) }, toast) });
    await userEvent.click(screen.getByRole("button", { name: "Undo: Hid Hades." }));
    await waitFor(() => expect(toast).toHaveBeenCalledWith("Nothing to undo: that change is too old or was already undone."));
  });

  it("names how long ago each change was", () => {
    act(() => void rememberChange("Hid Hades.", ["h"], Date.now() - 6 * 60_000));
    act(() => void rememberChange("Hid Celeste.", ["c"], Date.now() - 2 * 3_600_000));
    act(() => void rememberChange("Hid Balatro.", ["b"]));
    render(<RecentChanges />, { wrapper: wrap(fixtureApi(), vi.fn()) });
    expect(screen.getByText("6 min ago")).toBeInTheDocument();
    expect(screen.getByText("2h ago")).toBeInTheDocument();
    expect(screen.getByText("Just now")).toBeInTheDocument();
  });
});
