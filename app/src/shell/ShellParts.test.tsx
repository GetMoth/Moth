import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import App from "../App";
import { ApiContext } from "../api";
import { unavailableApi } from "../api/unavailable";
import { ToastProvider } from "../components/Toast";

vi.mock("./TvTopBar", () => ({
  TvTopBar: () => {
    throw new Error("top bar broke");
  },
}));

afterEach(() => window.history.replaceState(null, "", "/"));

describe("Shell parts", () => {
  it("a crashed TV top bar disappears alone and is recorded; the page stays", async () => {
    window.history.replaceState(null, "", "/?tv=1");
    const recordProblem = vi.fn(() => Promise.resolve());
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    const api = { ...unavailableApi, platform: "test", recordProblem, getLiveStatus: () => Promise.reject(new Error("No backend.")) };
    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <App showSplash={false} />
        </ToastProvider>
      </ApiContext.Provider>,
    );
    expect(await screen.findByRole("main")).toBeInTheDocument();
    expect(recordProblem).toHaveBeenCalledWith(expect.stringMatching(/^top bar failed to draw: top bar broke/), expect.any(String));
  });
});
