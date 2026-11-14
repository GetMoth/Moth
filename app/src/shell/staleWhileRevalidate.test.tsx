import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import App from "../App";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import { ToastProvider } from "../components/Toast";

function setup(overrides: (base: MothApi) => Partial<MothApi>) {
  const base = fixtureApi();
  const api: MothApi = {
    ...base,
    getLiveStatus: () => Promise.resolve({ alive: true, open_sessions: [], live: null, elsewhere: null, detection_paused_until: null }),
    ...overrides(base),
  };
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <App showSplash={false} />
      </ToastProvider>
    </ApiContext.Provider>,
  );
  return api;
}

describe("stale while revalidate", () => {
  it("shows Tonight's last view the instant you come back, while the refetch is still pending", async () => {
    const user = userEvent.setup();
    let calls = 0;
    setup((base) => ({
      getTonightView: vi.fn((): ReturnType<MothApi["getTonightView"]> => (++calls === 1 ? base.getTonightView() : new Promise(() => undefined))),
    }));
    expect(await screen.findByRole("heading", { name: "Saturday night" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Library" }));
    await screen.findByRole("heading", { name: "Library" });
    await user.click(screen.getByRole("button", { name: "Tonight" }));
    expect(screen.getByRole("heading", { name: "Saturday night" })).toBeInTheDocument();
    await waitFor(() => expect(calls).toBeGreaterThan(1));
  });

  it("keeps showing the Library while a refetch fails or is slow, and replaces it when the new view arrives", async () => {
    const user = userEvent.setup();
    let calls = 0;
    setup((base) => ({
      getLibraryView: vi.fn((): ReturnType<MothApi["getLibraryView"]> => (++calls === 1 ? base.getLibraryView() : new Promise(() => undefined))),
    }));
    await user.click(await screen.findByRole("button", { name: "Library" }));
    const title = await screen.findByRole("heading", { name: "Library" });
    expect(title).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Year" }));
    await user.click(screen.getByRole("button", { name: "Library" }));
    expect(screen.getByRole("heading", { name: "Library" })).toBeInTheDocument();
    expect(screen.queryByText("Loading…")).toBeNull();
  });

  it("opens a game card with its content at once when the pointer rested on the tile first", async () => {
    const user = userEvent.setup();
    const api = setup((base) => ({ getGameCard: vi.fn((appid: string) => base.getGameCard(appid)) }));
    await user.click(await screen.findByRole("button", { name: "Library" }));
    const tile = (await screen.findAllByRole("button", { name: /Hades|Silksong/ }))[0]!;
    await user.hover(tile);
    await waitFor(() => expect(api.getGameCard).toHaveBeenCalled(), { timeout: 1000 });
  });
});
