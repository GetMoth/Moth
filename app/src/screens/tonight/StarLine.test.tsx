import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api/context";
import type { MothApi } from "../../api/MothApi";
import type { StarFlow } from "../../bindings/StarFlow";
import { ToastProvider } from "../../components/Toast";
import { StarLine } from "./StarLine";

function setup(status: StarFlow[]) {
  const api = {
    getStarNudge: vi.fn(() => Promise.resolve({ show: true, available: true })),
    starStart: vi.fn(() => Promise.resolve<StarFlow>({ state: "waiting", user_code: "WDJB-MJHT", verification_uri: "https://github.com/login/device", expires_in: 900 })),
    starStatus: vi.fn(() => Promise.resolve(status.shift() ?? { state: "waiting", user_code: "WDJB-MJHT", verification_uri: "https://github.com/login/device", expires_in: 900 })),
    starCancel: vi.fn(() => Promise.resolve()),
    dismissStarNudge: vi.fn(() => Promise.resolve()),
    openLink: vi.fn(() => Promise.resolve()),
  } as unknown as MothApi;
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <StarLine />
      </ToastProvider>
    </ApiContext.Provider>,
  );
  return api;
}

describe("StarLine", () => {
  it("shows the code, waits for GitHub and thanks the person once it is starred", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const api = setup([{ state: "done" }]);
    await userEvent.click(await screen.findByRole("button", { name: "Star Moth on GitHub" }));
    expect(api.starStart).toHaveBeenCalledWith(true);
    expect(await screen.findByText("WDJB-MJHT")).toBeInTheDocument();
    expect(screen.getByText("Works for 15 minutes")).toBeInTheDocument();
    await act(() => vi.advanceTimersByTimeAsync(2100));
    expect(await screen.findByText("Thank you for the star!")).toBeInTheDocument();
    vi.useRealTimers();
  });

  it("Not now snoozes it and hides the line", async () => {
    const api = setup([]);
    await userEvent.click(await screen.findByRole("button", { name: "Not now" }));
    expect(api.dismissStarNudge).toHaveBeenCalled();
    expect(screen.queryByRole("region", { name: "Star Moth on GitHub" })).toBeNull();
  });

  it("shows a refused message with a link to GitHub instead of offline when GitHub refuses the star", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const api = setup([{ state: "refused" }]);
    await userEvent.click(await screen.findByRole("button", { name: "Star Moth on GitHub" }));
    await act(() => vi.advanceTimersByTimeAsync(2100));
    expect(await screen.findByText("GitHub didn't let Moth add the star.")).toBeInTheDocument();
    expect(screen.queryByText("Moth can't reach GitHub right now.")).toBeNull();
    expect(screen.getByText("github.com/GetMoth/Moth")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Open GitHub" }));
    expect(api.openLink).toHaveBeenCalledWith("https://github.com/GetMoth/Moth");
    vi.useRealTimers();
  });
});
