import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api/context";
import type { MothApi } from "../../api/MothApi";
import { ToastProvider } from "../../components/Toast";
import { CountNote } from "./CountNote";

function setup(seen: boolean) {
  const api = {
    getUpdateView: vi.fn(() => Promise.resolve({ count_me: true, count_note_seen: seen })),
    answerCount: vi.fn(() => Promise.resolve()),
    getCountRequest: vi.fn(() => Promise.resolve("https://updates.getmoth.app/v1/count?p=deb")),
  } as unknown as MothApi;
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <CountNote />
      </ToastProvider>
    </ApiContext.Provider>,
  );
  return api;
}

describe("CountNote", () => {
  it("shows until it is answered: nothing is saved on show, Leave me out answers off", async () => {
    const api = setup(false);
    expect(await screen.findByText("Moth now counts its users.")).toBeInTheDocument();
    expect(api.answerCount).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "Leave me out" }));
    expect(api.answerCount).toHaveBeenCalledWith(false);
    expect(screen.queryByText("Moth now counts its users.")).toBeNull();
  });

  it("Keep me in answers on", async () => {
    const api = setup(false);
    await userEvent.click(await screen.findByRole("button", { name: "Keep me in" }));
    expect(api.answerCount).toHaveBeenCalledWith(true);
    expect(screen.queryByText("Moth now counts its users.")).toBeNull();
  });

  it("stays hidden once the note was answered", async () => {
    const api = setup(true);
    await vi.waitFor(() => expect(api.getUpdateView).toHaveBeenCalled());
    expect(screen.queryByText("Moth now counts its users.")).toBeNull();
    expect(api.answerCount).not.toHaveBeenCalled();
  });
});
