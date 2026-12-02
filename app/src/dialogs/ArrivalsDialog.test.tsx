import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import { ToastProvider } from "../components/Toast";
import { ArrivalsPrompt } from "../shell/ArrivalsPrompt";
import { useLayer } from "../shell/context";
import { ShellProvider } from "../shell/ShellProvider";

function OpenCard({ close, id = "game" }: { close: () => void; id?: "game" | "rewind" }) {
  useLayer(id, true, close);
  return null;
}

function mount(api: MothApi, scope: string | null = null, cardClose?: () => void, under: "game" | "rewind" = "game") {
  const tree = (s: string | null) => (
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider initialScreen="year">
          {cardClose && <OpenCard close={cardClose} id={under} />}
          <ArrivalsPrompt scope={s} />
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>
  );
  const view = render(tree(scope));
  return { again: (s: string | null) => view.rerender(tree(s)) };
}

function withSpies(): MothApi {
  const base = fixtureApi();
  return { ...base, getArrivals: vi.fn(base.getArrivals.bind(base)), answerArrivals: vi.fn(base.answerArrivals.bind(base)) };
}

describe("ArrivalsPrompt", () => {
  it("asks about a three-game bundle and keeps what the buyer said", async () => {
    const user = userEvent.setup();
    const api = withSpies();
    mount(api);
    const dialog = await screen.findByRole("dialog", { name: "3 games arrived from Epic" });
    expect(dialog).toHaveTextContent("Did you buy them now, or did you have them before?");
    await user.click(screen.getByRole("button", { name: "Had them before" }));
    expect(api.answerArrivals).toHaveBeenCalledWith("Epic|2026-09-01", "before");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(await screen.findByText("Counted 3 games as owned before.")).toBeInTheDocument();
  });

  it("Bought now answers with the bought verdict", async () => {
    const user = userEvent.setup();
    const api = withSpies();
    mount(api);
    await user.click(await screen.findByRole("button", { name: "Bought now" }));
    expect(api.answerArrivals).toHaveBeenCalledWith("Epic|2026-09-01", "bought");
  });

  it("Escape is Decide later: closes without answering and asks again after the next sync", async () => {
    const user = userEvent.setup();
    const api = withSpies();
    const { again } = mount(api);
    await screen.findByRole("dialog");
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(api.answerArrivals).not.toHaveBeenCalled();

    again("all");
    again(null);
    expect(await screen.findByRole("dialog", { name: "3 games arrived from Epic" })).toBeInTheDocument();
  });

  it("Escape over an open game card closes only the question, not the card under it", async () => {
    const user = userEvent.setup();
    const cardClose = vi.fn();
    mount(withSpies(), null, cardClose);
    await screen.findByRole("dialog", { name: "3 games arrived from Epic" });
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(cardClose).not.toHaveBeenCalled();
  });

  it("waits while Rewind is playing", async () => {
    const api = withSpies();
    mount(api, null, vi.fn(), "rewind");
    await waitFor(() => expect(api.getArrivals).toHaveBeenCalled());
    await act(async () => undefined);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("Decide later button closes it, and the question stays hidden while a sync runs", async () => {
    const user = userEvent.setup();
    const api = withSpies();
    const { again } = mount(api);
    await user.click(await screen.findByRole("button", { name: "Decide later" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(api.answerArrivals).not.toHaveBeenCalled();
    await act(async () => again("all"));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("shows nothing when no bundle is waiting", async () => {
    const api = { ...fixtureApi(), getArrivals: vi.fn(() => Promise.resolve({ prompts: [] })) };
    mount(api);
    await waitFor(() => expect(api.getArrivals).toHaveBeenCalled());
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("stays quiet when the question cannot be loaded", async () => {
    const api = { ...fixtureApi(), getArrivals: vi.fn(() => Promise.reject(new Error("no"))) };
    mount(api);
    await waitFor(() => expect(api.getArrivals).toHaveBeenCalled());
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("keeps the question when the answer fails so it can be tried again", async () => {
    const user = userEvent.setup();
    const api = { ...withSpies(), answerArrivals: vi.fn(() => Promise.reject(new Error("disk full"))) };
    mount(api);
    await user.click(await screen.findByRole("button", { name: "Bought now" }));
    expect(await screen.findByText("disk full")).toBeInTheDocument();
    expect(screen.getByRole("dialog", { name: "3 games arrived from Epic" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Bought now" }));
    expect(api.answerArrivals).toHaveBeenCalledTimes(2);
  });
});
